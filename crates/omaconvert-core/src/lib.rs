//! OMA-Convert core logic (v1, Format Factory-style core only).
//! Pure helpers: media-kind detection, output planning that never
//! overwrites (same name gets " (2)", " (3)", ...), ffmpeg argument
//! building, and ffmpeg -progress parsing. The Tauri layer runs the
//! actual ffmpeg process; nothing here starts a conversion by itself.
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub const IMAGE_TARGETS: [&str; 4] = ["png", "jpg", "webp", "bmp"];
pub const AUDIO_TARGETS: [&str; 5] = ["mp3", "wav", "ogg", "flac", "m4a"];
pub const VIDEO_TARGETS: [&str; 3] = ["mp4", "webm", "mkv"];
/// Video height choices; 0 = keep the original size (never upscale).
pub const VIDEO_HEIGHTS: [u32; 5] = [0, 1080, 720, 480, 360];

const IMAGE_INPUTS: [&str; 10] = [
    "png", "jpg", "jpeg", "webp", "bmp", "gif", "tif", "tiff", "avif", "heic",
];
const AUDIO_INPUTS: [&str; 12] = [
    "mp3", "wav", "ogg", "oga", "flac", "m4a", "aac", "opus", "wma", "aiff", "aif", "amr",
];
const VIDEO_INPUTS: [&str; 15] = [
    "mp4", "webm", "mkv", "mov", "avi", "m4v", "mpg", "mpeg", "wmv", "flv", "ts", "m2ts",
    "3gp", "ogv", "vob",
];

pub fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn expand(p: &str) -> PathBuf {
    let p = p.trim();
    if p == "~" {
        return home_dir();
    }
    if let Some(rest) = p.strip_prefix("~/") {
        return home_dir().join(rest);
    }
    PathBuf::from(p)
}

pub fn ext_of(path: &str) -> String {
    Path::new(path)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// "image" / "audio" / "video" from the file extension; None = unsupported.
pub fn kind_of(path: &str) -> Option<&'static str> {
    let ext = ext_of(path);
    if IMAGE_INPUTS.contains(&ext.as_str()) {
        Some("image")
    } else if AUDIO_INPUTS.contains(&ext.as_str()) {
        Some("audio")
    } else if VIDEO_INPUTS.contains(&ext.as_str()) {
        Some("video")
    } else {
        None
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Options {
    pub image_format: String,
    pub audio_format: String,
    pub video_format: String,
    /// 0 = original, otherwise max height (1080/720/480/360).
    pub video_height: u32,
    /// "high" / "medium" / "small"
    pub quality: String,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            image_format: "jpg".into(),
            audio_format: "mp3".into(),
            video_format: "mp4".into(),
            video_height: 0,
            quality: "medium".into(),
        }
    }
}

impl Options {
    /// Unknown values fall back to the defaults, never to a guess the
    /// user did not pick from the lists the UI shows.
    pub fn normalized(mut self) -> Self {
        let pick = |v: &str, allowed: &[&str], fallback: &str| -> String {
            let v = v.trim().to_lowercase();
            if allowed.contains(&v.as_str()) {
                v
            } else {
                fallback.to_string()
            }
        };
        self.image_format = pick(&self.image_format, &IMAGE_TARGETS, "jpg");
        self.audio_format = pick(&self.audio_format, &AUDIO_TARGETS, "mp3");
        self.video_format = pick(&self.video_format, &VIDEO_TARGETS, "mp4");
        if !VIDEO_HEIGHTS.contains(&self.video_height) {
            self.video_height = 0;
        }
        self.quality = pick(&self.quality, &["high", "medium", "small"], "medium");
        self
    }

    pub fn target_for(&self, kind: &str) -> String {
        match kind {
            "image" => self.image_format.clone(),
            "audio" => self.audio_format.clone(),
            _ => self.video_format.clone(),
        }
    }

    fn q<'a>(&self, high: &'a str, medium: &'a str, small: &'a str) -> &'a str {
        match self.quality.as_str() {
            "high" => high,
            "small" => small,
            _ => medium,
        }
    }
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct PlanItem {
    pub input: String,
    /// Planned output path ("" when the file cannot be converted).
    pub output: String,
    /// image / audio / video / "" (unsupported)
    pub kind: String,
    pub target: String,
    pub size: u64,
    /// ready / missing / unsupported
    pub status: String,
    /// True when " (2)" numbering was needed so nothing is overwritten.
    pub renamed: bool,
    pub reason: String,
}

/// Plan every output before anything runs (the preview list).
/// `out_dir` empty = same folder as each source file.
/// An output name that already exists on disk, equals the input, or
/// was already planned in this batch gets " (2)", " (3)", ... —
/// the original and any existing file are never overwritten.
pub fn plan(inputs: &[String], out_dir: &str, options: &Options) -> Vec<PlanItem> {
    let opts = options.clone().normalized();
    let out_base = if out_dir.trim().is_empty() {
        None
    } else {
        Some(expand(out_dir))
    };
    let mut reserved: HashSet<String> = HashSet::new();
    let mut items = Vec::new();
    for input in inputs {
        let in_path = expand(input);
        let input_str = in_path.display().to_string();
        let meta = std::fs::metadata(&in_path).ok();
        let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        if meta.as_ref().map(|m| !m.is_file()).unwrap_or(true) {
            items.push(PlanItem {
                input: input_str,
                output: String::new(),
                kind: kind_of(input).unwrap_or("").into(),
                target: String::new(),
                size,
                status: "missing".into(),
                renamed: false,
                reason: "File not found (or it is a folder)".into(),
            });
            continue;
        }
        let kind = match kind_of(input) {
            Some(k) => k,
            None => {
                items.push(PlanItem {
                    input: input_str,
                    output: String::new(),
                    kind: String::new(),
                    target: String::new(),
                    size,
                    status: "unsupported".into(),
                    renamed: false,
                    reason: format!("Unsupported type: .{}", ext_of(input)),
                });
                continue;
            }
        };
        let target = opts.target_for(kind);
        let dir = out_base.clone().unwrap_or_else(|| {
            in_path
                .parent()
                .map(|p| p.to_path_buf())
                .unwrap_or_else(|| PathBuf::from("."))
        });
        let stem = in_path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "converted".into());
        let mut candidate = dir.join(format!("{stem}.{target}"));
        let mut renamed = false;
        let mut n = 2u32;
        while candidate == in_path
            || candidate.exists()
            || reserved.contains(&candidate.display().to_string().to_lowercase())
        {
            candidate = dir.join(format!("{stem} ({n}).{target}"));
            renamed = true;
            n += 1;
        }
        reserved.insert(candidate.display().to_string().to_lowercase());
        items.push(PlanItem {
            input: input_str,
            output: candidate.display().to_string(),
            kind: kind.into(),
            target,
            size,
            status: "ready".into(),
            renamed,
            reason: if renamed {
                "Same name exists — numbered so nothing is overwritten".into()
            } else {
                String::new()
            },
        });
    }
    items
}

/// Full ffmpeg argv (without the program name) for one file.
/// `-n` makes ffmpeg itself refuse to overwrite, as a second guard
/// behind the numbering in `plan`.
pub fn ffmpeg_args(input: &str, output: &str, kind: &str, target: &str, options: &Options) -> Vec<String> {
    let o = options.clone().normalized();
    let mut a: Vec<String> = [
        "-hide_banner", "-nostdin", "-n", "-i", input,
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let mut push = |parts: &[&str]| {
        for p in parts {
            a.push(p.to_string());
        }
    };
    match (kind, target) {
        ("image", "jpg") => push(&["-frames:v", "1", "-update", "1", "-q:v", o.q("2", "5", "10")]),
        ("image", "png") => push(&[
            "-frames:v",
            "1",
            "-update",
            "1",
            "-compression_level",
            o.q("9", "6", "3"),
        ]),
        ("image", "webp") => push(&[
            "-frames:v",
            "1",
            "-update",
            "1",
            "-c:v",
            "libwebp",
            "-quality",
            o.q("92", "80", "65"),
        ]),
        ("image", _) => push(&["-frames:v", "1", "-update", "1"]), // bmp
        ("audio", "mp3") => push(&["-vn", "-c:a", "libmp3lame", "-b:a", o.q("320k", "192k", "128k")]),
        ("audio", "wav") => push(&["-vn", "-c:a", "pcm_s16le"]),
        ("audio", "ogg") => push(&["-vn", "-c:a", "libvorbis", "-q:a", o.q("8", "5", "3")]),
        ("audio", "flac") => push(&[
            "-vn",
            "-c:a",
            "flac",
            "-compression_level",
            o.q("12", "8", "5"),
        ]),
        ("audio", _) => push(&["-vn", "-c:a", "aac", "-b:a", o.q("256k", "192k", "128k")]), // m4a
        ("video", "webm") => {
            if o.video_height > 0 {
                push(&["-vf", &scale_filter(o.video_height)]);
            }
            push(&[
                "-c:v", "libvpx-vp9", "-crf", o.q("24", "32", "40"), "-b:v", "0",
                "-row-mt", "1", "-c:a", "libopus", "-b:a", o.q("160k", "128k", "96k"),
            ]);
        }
        ("video", _) => {
            // mp4 / mkv
            if o.video_height > 0 {
                push(&["-vf", &scale_filter(o.video_height)]);
            }
            push(&[
                "-c:v", "libx264", "-crf", o.q("18", "23", "28"), "-preset",
                o.q("medium", "medium", "fast"), "-pix_fmt", "yuv420p",
                "-c:a", "aac", "-b:a", o.q("192k", "160k", "128k"),
            ]);
            if target == "mp4" {
                push(&["-movflags", "+faststart"]);
            }
        }
        _ => {}
    }
    push(&["-progress", "pipe:1", "-nostats", output]);
    a
}

/// Downscale-only scale filter: a smaller video keeps its size,
/// width stays even for yuv420p.
pub fn scale_filter(height: u32) -> String {
    format!("scale=w='if(gt(ih,{height}),-2,iw)':h='if(gt(ih,{height}),{height},ih)'")
}

/// One `key=value` line from `ffmpeg -progress pipe:1`.
/// Returns elapsed output time in microseconds when present.
pub fn parse_progress_us(line: &str) -> Option<u64> {
    let (key, value) = line.trim().split_once('=')?;
    match key {
        // out_time_ms is a historical ffmpeg misnomer: it is microseconds.
        "out_time_us" | "out_time_ms" => value.trim().parse::<u64>().ok(),
        _ => None,
    }
}

/// Percent for one file; None when the duration is unknown
/// (the UI then shows an indeterminate bar, never a fake %).
pub fn percent(done_us: u64, total_us: u64) -> Option<f64> {
    if total_us == 0 {
        return None;
    }
    Some(((done_us as f64 / total_us as f64) * 100.0).clamp(0.0, 100.0))
}

/// Last meaningful ffmpeg stderr lines, for the failure reason.
pub fn tail_error(stderr: &str) -> String {
    let lines: Vec<&str> = stderr
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect();
    let tail: Vec<&str> = lines.iter().rev().take(3).rev().cloned().collect();
    let joined = tail.join(" / ");
    if joined.chars().count() > 300 {
        joined.chars().take(300).collect::<String>() + "…"
    } else {
        joined
    }
}

pub fn human_bytes(n: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = n as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{n} B")
    } else if v >= 100.0 {
        format!("{v:.0} {}", UNITS[i])
    } else {
        format!("{v:.1} {}", UNITS[i])
    }
}
