//! OMA-Convert core logic (v3).
//! Pure helpers: media-kind detection, output planning that never
//! overwrites, per-file overrides, folder-structure preservation,
//! ffmpeg argument building (formats, stream copy, GPU encoders,
//! trim, target size, merge), and ffmpeg -progress parsing.
//! The Tauri layer runs the actual ffmpeg processes; nothing here
//! starts a conversion by itself.
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

pub const IMAGE_TARGETS: [&str; 8] = ["png", "jpg", "webp", "bmp", "avif", "tiff", "gif", "ico"];
pub const AUDIO_TARGETS: [&str; 7] = ["mp3", "wav", "ogg", "flac", "m4a", "opus", "aac"];
pub const VIDEO_TARGETS: [&str; 6] = ["mp4", "webm", "mkv", "mov", "avi", "gif"];
/// Video -> audio extraction targets (also valid as a video target).
pub const EXTRACT_TARGETS: [&str; 7] = AUDIO_TARGETS;
/// Video height choices; 0 = keep the original size (never upscale).
pub const VIDEO_HEIGHTS: [u32; 5] = [0, 1080, 720, 480, 360];
pub const CONCURRENCIES: [u32; 5] = [1, 2, 4, 8, 16];

const IMAGE_INPUTS: [&str; 12] = [
    "png", "jpg", "jpeg", "webp", "bmp", "gif", "tif", "tiff", "avif", "heic", "ico", "jxl",
];
const AUDIO_INPUTS: [&str; 13] = [
    "mp3", "wav", "ogg", "oga", "flac", "m4a", "aac", "opus", "wma", "aiff", "aif", "amr", "alac",
];
const VIDEO_INPUTS: [&str; 15] = [
    "mp4", "webm", "mkv", "mov", "avi", "m4v", "mpg", "mpeg", "wmv", "flv", "ts", "m2ts", "3gp",
    "ogv", "vob",
];

pub fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn expand(p: &str) -> PathBuf {
    let p = p.trim().trim_matches('"').trim_matches('\'');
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

fn default_true() -> bool {
    true
}
fn default_concurrency() -> u32 {
    4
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
    /// Parallel conversions: 1/2/4/8/16.
    #[serde(default = "default_concurrency")]
    pub concurrency: u32,
    /// Copy streams without re-encoding when the codecs already fit
    /// the target container (remux — near-instant, lossless).
    #[serde(default = "default_true")]
    pub stream_copy: bool,
    /// "auto" / "off" / "vaapi" / "nvenc" / "qsv". The Tauri layer
    /// resolves "auto" to a detected encoder (or "off") before use.
    pub gpu: String,
    /// Trim: start second (0 = from the beginning).
    pub trim_start: f64,
    /// Trim: end second (0 = to the end).
    pub trim_end: f64,
    /// Target output size in MB (0 = no target). Video/audio bitrate
    /// is derived from the duration when known.
    pub target_size_mb: f64,
    /// Keep the folder structure of folder-added files under the
    /// chosen output folder.
    #[serde(default = "default_true")]
    pub keep_structure: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            image_format: "jpg".into(),
            audio_format: "mp3".into(),
            video_format: "mp4".into(),
            video_height: 0,
            quality: "medium".into(),
            concurrency: 4,
            stream_copy: true,
            gpu: "auto".into(),
            trim_start: 0.0,
            trim_end: 0.0,
            target_size_mb: 0.0,
            keep_structure: true,
        }
    }
}

impl Options {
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
        let mut video_allowed: Vec<&str> = VIDEO_TARGETS.to_vec();
        video_allowed.extend(EXTRACT_TARGETS.iter());
        self.video_format = pick(&self.video_format, &video_allowed, "mp4");
        if !VIDEO_HEIGHTS.contains(&self.video_height) {
            self.video_height = 0;
        }
        self.quality = pick(&self.quality, &["high", "medium", "small"], "medium");
        if !CONCURRENCIES.contains(&self.concurrency) {
            // Nearest allowed value, never silently 1.
            self.concurrency = *CONCURRENCIES
                .iter()
                .min_by_key(|c| (**c as i64 - self.concurrency as i64).abs())
                .unwrap_or(&4);
        }
        self.gpu = pick(&self.gpu, &["auto", "off", "vaapi", "nvenc", "qsv"], "auto");
        if !(self.trim_start >= 0.0) {
            self.trim_start = 0.0;
        }
        if !(self.trim_end >= 0.0) {
            self.trim_end = 0.0;
        }
        if self.trim_end > 0.0 && self.trim_end <= self.trim_start {
            self.trim_end = 0.0;
        }
        if !(self.target_size_mb >= 0.0) {
            self.target_size_mb = 0.0;
        }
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

    /// Trimmed duration in seconds, when both bounds are known.
    pub fn trim_duration(&self) -> Option<f64> {
        if self.trim_end > self.trim_start && self.trim_end > 0.0 {
            Some(self.trim_end - self.trim_start)
        } else {
            None
        }
    }
}

/// One input file plus its per-file overrides. Empty/None fields
/// inherit the global options.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct JobInput {
    pub path: String,
    /// Relative folder (for folder-added files, structure keeping).
    pub rel_dir: String,
    /// Per-file target format override ("" = inherit).
    pub target: String,
    /// Per-file quality override ("" = inherit).
    pub quality: String,
    /// Per-file video height override (None = inherit).
    pub video_height: Option<u32>,
    pub trim_start: Option<f64>,
    pub trim_end: Option<f64>,
    pub target_size_mb: Option<f64>,
}

impl JobInput {
    pub fn simple(path: &str) -> Self {
        JobInput {
            path: path.to_string(),
            ..Default::default()
        }
    }
}

/// Effective options for one file (global + per-file overrides).
pub fn effective_options(options: &Options, job: Option<&JobInput>) -> Options {
    let mut o = options.clone();
    if let Some(j) = job {
        if !j.quality.trim().is_empty() {
            o.quality = j.quality.clone();
        }
        if let Some(h) = j.video_height {
            o.video_height = h;
        }
        if let Some(v) = j.trim_start {
            o.trim_start = v;
        }
        if let Some(v) = j.trim_end {
            o.trim_end = v;
        }
        if let Some(v) = j.target_size_mb {
            o.target_size_mb = v;
        }
    }
    o.normalized()
}

/// Valid target for a kind, honouring a per-file override.
pub fn target_for_job(options: &Options, job: Option<&JobInput>, kind: &str) -> String {
    if let Some(j) = job {
        let t = j.target.trim().to_lowercase();
        let allowed: &[&str] = match kind {
            "image" => &IMAGE_TARGETS,
            "audio" => &AUDIO_TARGETS,
            _ => &[],
        };
        if kind == "video" {
            if VIDEO_TARGETS.contains(&t.as_str()) || EXTRACT_TARGETS.contains(&t.as_str()) {
                return t;
            }
        } else if allowed.contains(&t.as_str()) {
            return t;
        }
    }
    options.clone().normalized().target_for(kind)
}

/// ffprobe facts about one input (filled by the Tauri layer).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct ProbeInfo {
    pub duration_us: u64,
    pub video_codec: String,
    pub audio_codec: String,
    pub width: u32,
    pub height: u32,
    pub has_audio: bool,
    pub has_video: bool,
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
    /// Relative folder kept under the output folder ("" = none).
    pub rel_dir: String,
}

fn safe_rel_dir(rel: &str) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in Path::new(rel).components() {
        if let Component::Normal(c) = comp {
            out.push(c);
        }
    }
    out
}

/// Plan every output before anything runs (the preview list).
/// `out_dir` empty = same folder as each source file. With
/// keep_structure, folder-added files keep their relative folder
/// under `out_dir`. Existing names get " (2)", " (3)", ... —
/// nothing is ever overwritten.
pub fn plan_jobs(jobs: &[JobInput], out_dir: &str, options: &Options) -> Vec<PlanItem> {
    let opts = options.clone().normalized();
    let out_base = if out_dir.trim().is_empty() {
        None
    } else {
        Some(expand(out_dir))
    };
    let mut reserved: HashSet<String> = HashSet::new();
    let mut items = Vec::new();
    for job in jobs {
        let in_path = expand(&job.path);
        let input_str = in_path.display().to_string();
        let meta = std::fs::metadata(&in_path).ok();
        let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        let rel = safe_rel_dir(&job.rel_dir);
        let rel_str = rel.display().to_string();
        if meta.as_ref().map(|m| !m.is_file()).unwrap_or(true) {
            items.push(PlanItem {
                input: input_str,
                output: String::new(),
                kind: kind_of(&job.path).unwrap_or("").into(),
                target: String::new(),
                size,
                status: "missing".into(),
                renamed: false,
                reason: "File not found (or it is a folder)".into(),
                rel_dir: rel_str,
            });
            continue;
        }
        let kind = match kind_of(&job.path) {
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
                    reason: format!("Unsupported type: .{}", ext_of(&job.path)),
                    rel_dir: rel_str,
                });
                continue;
            }
        };
        let target = target_for_job(&opts, Some(job), kind);
        let dir = match &out_base {
            Some(base) => {
                if opts.keep_structure && !rel.as_os_str().is_empty() {
                    base.join(&rel)
                } else {
                    base.clone()
                }
            }
            None => in_path
                .parent()
                .map(|p| p.to_path_buf())
                .unwrap_or_else(|| PathBuf::from(".")),
        };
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
            rel_dir: rel_str,
        });
    }
    items
}

/// Backwards-compatible plan for plain path lists.
pub fn plan(inputs: &[String], out_dir: &str, options: &Options) -> Vec<PlanItem> {
    let jobs: Vec<JobInput> = inputs.iter().map(|p| JobInput::simple(p)).collect();
    plan_jobs(&jobs, out_dir, options)
}

/// Can the streams be copied (remuxed) into the target container
/// without re-encoding? Only when the user enabled stream copy, no
/// resize/target-size is requested, and the probed codecs fit.
pub fn can_stream_copy(
    kind: &str,
    target: &str,
    options: &Options,
    probe: Option<&ProbeInfo>,
) -> bool {
    let o = options.clone().normalized();
    if !o.stream_copy || o.target_size_mb > 0.0 {
        return false;
    }
    let p = match probe {
        Some(p) => p,
        None => return false,
    };
    let v = p.video_codec.to_lowercase();
    let a = p.audio_codec.to_lowercase();
    match kind {
        "image" => {
            // Same still-image codec in the same container.
            matches!(
                (target, v.as_str()),
                ("png", "png")
                    | ("jpg", "mjpeg")
                    | ("webp", "webp")
                    | ("bmp", "bmp")
                    | ("avif", "av1")
                    | ("tiff", "tiff")
                    | ("gif", "gif")
            )
        }
        "audio" => matches!(
            (target, a.as_str()),
            ("mp3", "mp3")
                | ("flac", "flac")
                | ("ogg", "vorbis")
                | ("opus", "opus")
                | ("m4a", "aac")
                | ("aac", "aac")
                | ("wav", "pcm_s16le")
                | ("wav", "pcm_s24le")
                | ("wav", "pcm_f32le")
        ),
        "video" => {
            if o.video_height > 0 && p.height > o.video_height {
                return false; // resize requested
            }
            if EXTRACT_TARGETS.contains(&target) {
                // Audio extraction by copy when the audio codec fits.
                return matches!(
                    (target, a.as_str()),
                    ("mp3", "mp3")
                        | ("flac", "flac")
                        | ("ogg", "vorbis")
                        | ("opus", "opus")
                        | ("m4a", "aac")
                        | ("aac", "aac")
                );
            }
            let video_ok = match target {
                "mp4" | "mov" => matches!(v.as_str(), "h264" | "hevc" | "av1" | "mpeg4"),
                "mkv" => !v.is_empty(),
                "webm" => matches!(v.as_str(), "vp8" | "vp9" | "av1"),
                "avi" => matches!(v.as_str(), "mpeg4" | "h264" | "msmpeg4v3"),
                _ => false,
            };
            let audio_ok = !p.has_audio
                || match target {
                    "mp4" | "mov" => matches!(a.as_str(), "aac" | "mp3" | "alac"),
                    "mkv" => true,
                    "webm" => matches!(a.as_str(), "opus" | "vorbis"),
                    "avi" => matches!(a.as_str(), "mp3" | "aac" | "ac3"),
                    _ => false,
                };
            video_ok && audio_ok
        }
        _ => false,
    }
}

/// Bitrates (video_kbps, audio_kbps) for a target size, when the
/// (trimmed) duration is known.
pub fn target_bitrates(options: &Options, probe: Option<&ProbeInfo>) -> Option<(u32, u32)> {
    let o = options.clone().normalized();
    if o.target_size_mb <= 0.0 {
        return None;
    }
    let dur = match o.trim_duration() {
        Some(d) => d,
        None => {
            let p = probe?;
            if p.duration_us == 0 {
                return None;
            }
            (p.duration_us as f64 / 1_000_000.0 - o.trim_start).max(0.1)
        }
    };
    // MB -> kilobits, with 2% container headroom.
    let total_kbps = (o.target_size_mb * 8192.0 * 0.98 / dur) as i64;
    if total_kbps < 48 {
        return Some((32, 32));
    }
    let audio = if total_kbps > 400 { 128 } else { 64 };
    let video = (total_kbps - audio as i64).max(32) as u32;
    Some((video, audio))
}

fn audio_codec_args(target: &str, o: &Options, audio_kbps: Option<u32>) -> Vec<String> {
    let br = |def: &str| match audio_kbps {
        Some(k) => format!("{k}k"),
        None => def.to_string(),
    };
    let parts: Vec<String> = match target {
        "mp3" => vec![
            "-vn".into(),
            "-c:a".into(),
            "libmp3lame".into(),
            "-b:a".into(),
            br(o.q("320k", "192k", "128k")),
        ],
        "wav" => vec!["-vn".into(), "-c:a".into(), "pcm_s16le".into()],
        "ogg" => vec![
            "-vn".into(),
            "-c:a".into(),
            "libvorbis".into(),
            "-q:a".into(),
            o.q("8", "5", "3").into(),
        ],
        "flac" => vec![
            "-vn".into(),
            "-c:a".into(),
            "flac".into(),
            "-compression_level".into(),
            o.q("12", "8", "5").into(),
        ],
        "opus" => vec![
            "-vn".into(),
            "-c:a".into(),
            "libopus".into(),
            "-b:a".into(),
            br(o.q("192k", "128k", "96k")),
        ],
        // m4a / aac
        _ => vec![
            "-vn".into(),
            "-c:a".into(),
            "aac".into(),
            "-b:a".into(),
            br(o.q("256k", "192k", "128k")),
        ],
    };
    parts
}

fn gpu_encoder(gpu: &str) -> Option<&'static str> {
    match gpu {
        "vaapi" => Some("h264_vaapi"),
        "nvenc" => Some("h264_nvenc"),
        "qsv" => Some("h264_qsv"),
        _ => None,
    }
}

/// Full ffmpeg argv (without the program name) for one file.
/// `-n` makes ffmpeg itself refuse to overwrite.
pub fn ffmpeg_args_probe(
    input: &str,
    output: &str,
    kind: &str,
    target: &str,
    options: &Options,
    probe: Option<&ProbeInfo>,
) -> Vec<String> {
    let o = options.clone().normalized();
    let copy = can_stream_copy(kind, target, &o, probe);
    let extract = kind == "video" && EXTRACT_TARGETS.contains(&target);
    let gpu = if kind == "video" && !extract && !copy && target != "webm" && target != "gif" {
        gpu_encoder(&o.gpu)
    } else {
        None
    };

    let mut a: Vec<String> = vec!["-hide_banner".into(), "-nostdin".into(), "-n".into()];
    if gpu == Some("h264_vaapi") {
        a.push("-vaapi_device".into());
        a.push("/dev/dri/renderD128".into());
    }
    if o.trim_start > 0.0 && kind != "image" {
        a.push("-ss".into());
        a.push(format!("{:.3}", o.trim_start));
    }
    a.push("-i".into());
    a.push(input.to_string());
    let push = |a: &mut Vec<String>, parts: &[&str]| {
        for p in parts {
            a.push(p.to_string());
        }
    };

    if copy {
        match kind {
            "image" => push(&mut a, &["-frames:v", "1", "-update", "1", "-c:v", "copy"]),
            "audio" => push(&mut a, &["-vn", "-c:a", "copy"]),
            _ if extract => push(&mut a, &["-vn", "-c:a", "copy"]),
            _ => {
                push(&mut a, &["-c", "copy"]);
                if target == "mp4" || target == "mov" {
                    push(&mut a, &["-movflags", "+faststart"]);
                }
            }
        }
    } else {
        let bitrates = target_bitrates(&o, probe);
        match kind {
            "image" => match target {
                "jpg" => push(&mut a, &["-frames:v", "1", "-update", "1", "-q:v", o.q("2", "5", "10")]),
                "png" => push(&mut a, &["-frames:v", "1", "-update", "1", "-compression_level", o.q("9", "6", "3")]),
                "webp" => push(&mut a, &["-frames:v", "1", "-update", "1", "-c:v", "libwebp", "-quality", o.q("92", "80", "65")]),
                "avif" => push(&mut a, &["-frames:v", "1", "-update", "1", "-c:v", "libaom-av1", "-still-picture", "1", "-crf", o.q("18", "28", "38"), "-b:v", "0", "-cpu-used", "6"]),
                "tiff" => push(&mut a, &["-frames:v", "1", "-update", "1", "-c:v", "tiff", "-compression_algo", "deflate"]),
                "gif" => push(&mut a, &["-frames:v", "1", "-update", "1", "-c:v", "gif"]),
                "ico" => push(&mut a, &[
                    "-frames:v", "1", "-update", "1",
                    "-vf", "scale=w='min(256,iw)':h='min(256,ih)':force_original_aspect_ratio=decrease,format=rgba",
                    "-c:v", "png",
                ]),
                _ => push(&mut a, &["-frames:v", "1", "-update", "1"]), // bmp
            },
            "audio" => {
                let ak = bitrates.map(|(_, a)| a);
                a.extend(audio_codec_args(target, &o, ak));
            }
            "video" if extract => {
                let ak = bitrates.map(|(_, a)| a);
                a.extend(audio_codec_args(target, &o, ak));
            }
            "video" if target == "gif" => {
                let h = if o.video_height > 0 { o.video_height } else { 480 };
                let fc = format!(
                    "fps=12,scale=w=-2:h='min({h},ih)':flags=lanczos,split[s0][s1];[s0]palettegen[p];[s1][p]paletteuse"
                );
                push(&mut a, &["-filter_complex", &fc, "-an", "-loop", "0"]);
            }
            "video" if target == "webm" => {
                if o.video_height > 0 {
                    let vf = scale_filter(o.video_height);
                    push(&mut a, &["-vf", &vf]);
                }
                match bitrates {
                    Some((vk, ak)) => {
                        let vb = format!("{vk}k");
                        let ab = format!("{ak}k");
                        push(&mut a, &["-c:v", "libvpx-vp9", "-b:v", &vb, "-row-mt", "1", "-c:a", "libopus", "-b:a", &ab]);
                    }
                    None => push(&mut a, &[
                        "-c:v", "libvpx-vp9", "-crf", o.q("24", "32", "40"), "-b:v", "0",
                        "-row-mt", "1", "-c:a", "libopus", "-b:a", o.q("160k", "128k", "96k"),
                    ]),
                }
            }
            "video" if target == "avi" && gpu.is_none() => {
                if o.video_height > 0 {
                    let vf = scale_filter(o.video_height);
                    push(&mut a, &["-vf", &vf]);
                }
                match bitrates {
                    Some((vk, ak)) => {
                        let vb = format!("{vk}k");
                        let ab = format!("{ak}k");
                        push(&mut a, &["-c:v", "mpeg4", "-b:v", &vb, "-c:a", "libmp3lame", "-b:a", &ab]);
                    }
                    None => push(&mut a, &[
                        "-c:v", "mpeg4", "-q:v", o.q("3", "5", "8"),
                        "-c:a", "libmp3lame", "-b:a", o.q("192k", "160k", "128k"),
                    ]),
                }
            }
            "video" => {
                // mp4 / mkv / mov / avi(GPU)
                if let Some(enc) = gpu {
                    if enc == "h264_vaapi" {
                        let vf = if o.video_height > 0 {
                            format!("{},format=nv12,hwupload", scale_filter(o.video_height))
                        } else {
                            "format=nv12,hwupload".to_string()
                        };
                        push(&mut a, &["-vf", &vf]);
                    } else if o.video_height > 0 {
                        let vf = scale_filter(o.video_height);
                        push(&mut a, &["-vf", &vf]);
                    }
                    push(&mut a, &["-c:v", enc]);
                    match bitrates {
                        Some((vk, _)) => {
                            let vb = format!("{vk}k");
                            push(&mut a, &["-b:v", &vb, "-maxrate", &vb]);
                        }
                        None => match enc {
                            "h264_nvenc" => push(&mut a, &["-cq", o.q("19", "24", "29"), "-b:v", "0", "-preset", "p4"]),
                            "h264_qsv" => push(&mut a, &["-global_quality", o.q("19", "24", "29")]),
                            _ => push(&mut a, &["-qp", o.q("19", "24", "29")]),
                        },
                    }
                } else {
                    if o.video_height > 0 {
                        let vf = scale_filter(o.video_height);
                        push(&mut a, &["-vf", &vf]);
                    }
                    match bitrates {
                        Some((vk, _)) => {
                            let vb = format!("{vk}k");
                            let buf = format!("{}k", vk * 2);
                            push(&mut a, &[
                                "-c:v", "libx264", "-b:v", &vb, "-maxrate", &vb,
                                "-bufsize", &buf, "-preset", "medium", "-pix_fmt", "yuv420p",
                            ]);
                        }
                        None => push(&mut a, &[
                            "-c:v", "libx264", "-crf", o.q("18", "23", "28"), "-preset",
                            o.q("medium", "medium", "fast"), "-pix_fmt", "yuv420p",
                        ]),
                    }
                }
                let ab = match bitrates {
                    Some((_, ak)) => format!("{ak}k"),
                    None => o.q("192k", "160k", "128k").to_string(),
                };
                if target == "avi" {
                    push(&mut a, &["-c:a", "libmp3lame", "-b:a", &ab]);
                } else {
                    push(&mut a, &["-c:a", "aac", "-b:a", &ab]);
                }
                if target == "mp4" || target == "mov" {
                    push(&mut a, &["-movflags", "+faststart"]);
                }
            }
            _ => {}
        }
    }

    if kind != "image" {
        if let Some(d) = o.trim_duration() {
            a.push("-t".into());
            a.push(format!("{d:.3}"));
        }
    }
    push(&mut a, &["-progress", "pipe:1", "-nostats", output]);
    a
}

/// Backwards-compatible args without probe info (no stream copy).
pub fn ffmpeg_args(
    input: &str,
    output: &str,
    kind: &str,
    target: &str,
    options: &Options,
) -> Vec<String> {
    ffmpeg_args_probe(input, output, kind, target, options, None)
}

/// ffmpeg argv to merge files listed in a concat-demuxer list file.
/// `copy` = stream copy (same codecs); otherwise re-encode.
pub fn merge_args(
    list_file: &str,
    output: &str,
    kind: &str,
    target: &str,
    options: &Options,
    copy: bool,
) -> Vec<String> {
    let o = options.clone().normalized();
    let mut a: Vec<String> = [
        "-hide_banner",
        "-nostdin",
        "-n",
        "-f",
        "concat",
        "-safe",
        "0",
        "-i",
        list_file,
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    if copy {
        a.push("-c".into());
        a.push("copy".into());
    } else if kind == "audio" {
        a.extend(audio_codec_args(target, &o, None));
    } else if target == "webm" {
        for p in [
            "-c:v",
            "libvpx-vp9",
            "-crf",
            o.q("24", "32", "40"),
            "-b:v",
            "0",
            "-row-mt",
            "1",
            "-c:a",
            "libopus",
            "-b:a",
            o.q("160k", "128k", "96k"),
        ] {
            a.push(p.to_string());
        }
    } else if target == "avi" {
        for p in [
            "-c:v",
            "mpeg4",
            "-q:v",
            o.q("3", "5", "8"),
            "-c:a",
            "libmp3lame",
            "-b:a",
            o.q("192k", "160k", "128k"),
        ] {
            a.push(p.to_string());
        }
    } else {
        for p in [
            "-c:v",
            "libx264",
            "-crf",
            o.q("18", "23", "28"),
            "-preset",
            "medium",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-b:a",
            o.q("192k", "160k", "128k"),
        ] {
            a.push(p.to_string());
        }
    }
    if target == "mp4" || target == "mov" {
        a.push("-movflags".into());
        a.push("+faststart".into());
    }
    a.push("-progress".into());
    a.push("pipe:1".into());
    a.push("-nostats".into());
    a.push(output.to_string());
    a
}

/// One line of a concat-demuxer list file (single quotes escaped).
pub fn concat_list_line(path: &str) -> String {
    format!("file '{}'", path.replace('\'', "'\\''"))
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

/// `speed=1.23x` from -progress -> 1.23 (times realtime).
pub fn parse_progress_speed(line: &str) -> Option<f64> {
    let (key, value) = line.trim().split_once('=')?;
    if key != "speed" {
        return None;
    }
    value.trim().trim_end_matches('x').parse::<f64>().ok()
}

/// `total_size=12345` from -progress -> output bytes so far.
pub fn parse_progress_size(line: &str) -> Option<u64> {
    let (key, value) = line.trim().split_once('=')?;
    if key != "total_size" {
        return None;
    }
    value.trim().parse::<u64>().ok()
}

/// Percent for one file; None when the duration is unknown.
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

/// Run `f(slot)` for slot in 0..count on `workers` threads.
/// Results come back in slot order. At most `workers` calls run at
/// once, and a freed worker immediately takes the next slot.
pub fn run_parallel<T, F>(count: usize, workers: usize, f: F) -> Vec<T>
where
    T: Send,
    F: Fn(usize) -> T + Sync,
{
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;
    let results: Mutex<Vec<Option<T>>> = Mutex::new((0..count).map(|_| None).collect());
    let next = AtomicUsize::new(0);
    let workers = workers.clamp(1, 16).min(count.max(1));
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                let slot = next.fetch_add(1, Ordering::SeqCst);
                if slot >= count {
                    break;
                }
                let value = f(slot);
                results.lock().unwrap()[slot] = Some(value);
            });
        }
    });
    results
        .into_inner()
        .unwrap()
        .into_iter()
        .map(|o| o.expect("every slot ran"))
        .collect()
}
