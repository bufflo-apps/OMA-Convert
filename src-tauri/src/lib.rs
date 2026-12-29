// OMA-Convert v3 - image/audio/video converter.
// Nothing converts automatically: adding files/folders only builds a
// preview plan; conversion starts from the Convert button after a
// preview + confirm. Outputs are numbered instead of overwriting.
// v3: concurrent conversions (1/2/4/8/16) with per-file graph/speed/
// time, stream copy (remux), GPU encoder detection (VAAPI/NVENC/QSV
// with CPU fallback), more formats, audio extraction, trim, merge,
// per-file settings, presets (frontend), target size, folder add
// with structure keeping, failed-only retry (frontend).
use omaconvert_core::{
    concat_list_line, effective_options, expand, ffmpeg_args_probe, home_dir, kind_of, merge_args,
    parse_progress_size, parse_progress_speed, parse_progress_us, percent, plan_jobs, run_parallel,
    tail_error, JobInput, Options, PlanItem, ProbeInfo,
};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashSet;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::Emitter;

struct AppState {
    cancel: Arc<AtomicBool>,
    cancelled: Arc<Mutex<HashSet<usize>>>,
    running: Arc<AtomicBool>,
    initial_paths: Vec<String>,
}

fn settings_path() -> PathBuf {
    home_dir().join(".local/share/omaconvert/settings.json")
}

#[tauri::command]
fn load_settings() -> Value {
    let p = settings_path();
    for cand in [p.clone(), p.with_extension("json.bak")] {
        if let Some(v) = std::fs::read_to_string(&cand)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
        {
            return v;
        }
    }
    serde_json::json!({})
}

#[tauri::command]
fn save_settings(settings: Value) -> Result<(), String> {
    let p = settings_path();
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    if p.exists() {
        let _ = std::fs::copy(&p, p.with_extension("json.bak"));
    }
    std::fs::rename(&tmp, &p).map_err(|e| e.to_string())
}

#[tauri::command]
fn memory_usage() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|t| {
            t.lines()
                .find(|l| l.starts_with("VmRSS:"))
                .and_then(|l| l.split_whitespace().nth(1))
                .and_then(|v| v.parse::<u64>().ok())
        })
        .map(|kb| kb / 1024)
        .unwrap_or(0)
}

#[tauri::command]
fn home() -> String {
    home_dir().display().to_string()
}

#[tauri::command]
fn initial_files(state: tauri::State<'_, Arc<AppState>>) -> Vec<String> {
    state.initial_paths.clone()
}

fn which(bin: &str) -> bool {
    Command::new("sh")
        .args(["-c", &format!("command -v {bin}")])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn is_arch() -> bool {
    which("pacman") && !which("apt")
}

fn install_hint(pkg: &str) -> String {
    if is_arch() {
        format!("sudo pacman -S {pkg}")
    } else {
        format!("sudo apt install {pkg}")
    }
}

#[derive(Serialize, Clone)]
struct FfmpegStatus {
    found: bool,
    version: String,
    hint: String,
}

#[tauri::command]
fn ffmpeg_status() -> FfmpegStatus {
    if !which("ffmpeg") {
        return FfmpegStatus {
            found: false,
            version: String::new(),
            hint: install_hint("ffmpeg"),
        };
    }
    let version = Command::new("ffmpeg")
        .arg("-version")
        .output()
        .ok()
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .next()
                .unwrap_or("")
                .trim()
                .to_string()
        })
        .unwrap_or_default();
    FfmpegStatus {
        found: true,
        version,
        hint: String::new(),
    }
}

/* ---------- GPU detection (real test encode, cached) ---------- */

#[derive(Serialize, Clone)]
struct GpuStatus {
    /// Encoders that actually encoded a test frame: vaapi/nvenc/qsv.
    available: Vec<String>,
    /// What "auto" picks ("" = CPU).
    auto_pick: String,
}

fn gpu_test(gpu: &str) -> bool {
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-hide_banner", "-nostdin", "-loglevel", "error"]);
    match gpu {
        "vaapi" => {
            if !Path::new("/dev/dri/renderD128").exists() {
                return false;
            }
            cmd.args(["-vaapi_device", "/dev/dri/renderD128"]);
        }
        "qsv" => {
            cmd.args(["-init_hw_device", "qsv=hw", "-filter_hw_device", "hw"]);
        }
        _ => {}
    }
    cmd.args([
        "-f",
        "lavfi",
        "-i",
        "testsrc=size=128x128:rate=5:duration=0.4",
    ]);
    match gpu {
        "vaapi" => {
            cmd.args(["-vf", "format=nv12,hwupload", "-c:v", "h264_vaapi"]);
        }
        "nvenc" => {
            cmd.args(["-c:v", "h264_nvenc"]);
        }
        "qsv" => {
            cmd.args([
                "-vf",
                "format=nv12,hwupload=extra_hw_frames=64",
                "-c:v",
                "h264_qsv",
            ]);
        }
        _ => return false,
    }
    cmd.args(["-f", "null", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn gpu_available() -> Vec<String> {
    static CACHE: OnceLock<Vec<String>> = OnceLock::new();
    CACHE
        .get_or_init(|| {
            if !which("ffmpeg") {
                return Vec::new();
            }
            // Encoder must exist in this ffmpeg build AND really encode.
            let encoders = Command::new("ffmpeg")
                .args(["-hide_banner", "-encoders"])
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
                .unwrap_or_default();
            let mut out = Vec::new();
            for (gpu, enc) in [
                ("vaapi", "h264_vaapi"),
                ("nvenc", "h264_nvenc"),
                ("qsv", "h264_qsv"),
            ] {
                if encoders.contains(enc) && gpu_test(gpu) {
                    out.push(gpu.to_string());
                }
            }
            out
        })
        .clone()
}

#[tauri::command]
async fn gpu_status() -> GpuStatus {
    tauri::async_runtime::spawn_blocking(|| {
        let available = gpu_available();
        GpuStatus {
            auto_pick: available.first().cloned().unwrap_or_default(),
            available,
        }
    })
    .await
    .unwrap_or(GpuStatus {
        available: Vec::new(),
        auto_pick: String::new(),
    })
}

/// Resolve gpu=auto to a detected encoder (or "off" = CPU).
fn resolve_gpu(options: &Options) -> Options {
    let mut o = options.clone().normalized();
    if o.gpu == "auto" {
        o.gpu = gpu_available()
            .first()
            .cloned()
            .unwrap_or_else(|| "off".into());
    } else if o.gpu != "off" && !gpu_available().contains(&o.gpu) {
        // Picked GPU is not actually usable here: CPU, not a failure.
        o.gpu = "off".into();
    }
    o
}

/* ---------- pickers / folder scan ---------- */

fn run_cmd(argv: &[String]) -> Result<String, String> {
    if argv.is_empty() {
        return Err("empty command".into());
    }
    match Command::new(&argv[0]).args(&argv[1..]).output() {
        Ok(out) if out.status.success() => Ok(String::from_utf8_lossy(&out.stdout).to_string()),
        Ok(out) => {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            Err(if err.is_empty() {
                format!("{} exited with {}", argv[0], out.status)
            } else {
                format!("{}: {}", argv[0], err)
            })
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Err(format!("{} is not installed", argv[0]))
        }
        Err(e) => Err(format!("{}: {e}", argv[0])),
    }
}

fn picker_start(current: &str) -> String {
    let p = expand(current);
    if p.is_dir() {
        p.display().to_string()
    } else {
        home_dir().display().to_string()
    }
}

fn picker_missing_error() -> String {
    format!(
        "No file picker found (kdialog/zenity). Install one: {}",
        install_hint("kdialog")
    )
}

#[tauri::command]
async fn pick_files(current: String) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let start = picker_start(&current);
        if which("kdialog") {
            return match run_cmd(&[
                "kdialog".into(),
                "--getopenfilename".into(),
                start,
                "*.png *.jpg *.jpeg *.webp *.bmp *.gif *.tif *.tiff *.avif *.ico *.mp3 *.wav *.ogg *.flac *.m4a *.aac *.opus *.mp4 *.webm *.mkv *.mov *.avi *.m4v *.mpg *.mpeg *.wmv|Media files".into(),
                "--multiple".into(),
                "--separate-output".into(),
            ]) {
                Ok(out) => Ok(out
                    .lines()
                    .map(|l| l.trim().to_string())
                    .filter(|l| !l.is_empty())
                    .collect()),
                Err(_) => Ok(Vec::new()),
            };
        }
        if which("zenity") {
            return match run_cmd(&[
                "zenity".into(),
                "--file-selection".into(),
                "--multiple".into(),
                "--separator=\n".into(),
                format!("--filename={start}/"),
            ]) {
                Ok(out) => Ok(out
                    .lines()
                    .map(|l| l.trim().to_string())
                    .filter(|l| !l.is_empty())
                    .collect()),
                Err(_) => Ok(Vec::new()),
            };
        }
        Err(picker_missing_error())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn pick_folder(current: String) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let start = picker_start(&current);
        if which("kdialog") {
            return match run_cmd(&["kdialog".into(), "--getexistingdirectory".into(), start]) {
                Ok(out) => {
                    let p = out.trim().to_string();
                    Ok(if p.is_empty() { None } else { Some(p) })
                }
                Err(_) => Ok(None),
            };
        }
        if which("zenity") {
            return match run_cmd(&[
                "zenity".into(),
                "--file-selection".into(),
                "--directory".into(),
                format!("--filename={start}/"),
            ]) {
                Ok(out) => {
                    let p = out.trim().to_string();
                    Ok(if p.is_empty() { None } else { Some(p) })
                }
                Err(_) => Ok(None),
            };
        }
        Err(picker_missing_error())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Recursively list supported media in a folder. rel_dir keeps the
/// folder itself + subfolders, so structure keeping reproduces it
/// under the output folder.
#[tauri::command]
async fn scan_folder(path: String) -> Result<Vec<JobInput>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let root = expand(&path);
        if !root.is_dir() {
            return Err(format!("Not a folder: {}", root.display()));
        }
        let base = root
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| root.clone());
        let mut out: Vec<JobInput> = Vec::new();
        let mut stack = vec![root.clone()];
        while let Some(dir) = stack.pop() {
            let entries = match std::fs::read_dir(&dir) {
                Ok(e) => e,
                Err(_) => continue,
            };
            let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
            paths.sort();
            for p in paths {
                let name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                if name.starts_with('.') {
                    continue;
                }
                if p.is_dir() {
                    stack.push(p);
                } else if p.is_file() && kind_of(&p.display().to_string()).is_some() {
                    let rel_dir = p
                        .parent()
                        .and_then(|d| d.strip_prefix(&base).ok())
                        .map(|r| r.display().to_string())
                        .unwrap_or_default();
                    out.push(JobInput {
                        path: p.display().to_string(),
                        rel_dir,
                        ..Default::default()
                    });
                }
                if out.len() >= 100_000 {
                    break;
                }
            }
        }
        out.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(out)
    })
    .await
    .map_err(|e| e.to_string())?
}

/* ---------- probe ---------- */

fn probe_one(path: &str) -> ProbeInfo {
    let mut info = ProbeInfo::default();
    if !which("ffprobe") {
        return info;
    }
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration:stream=codec_type,codec_name,width,height",
            "-of",
            "json",
            path,
        ])
        .output();
    let text = match out {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).to_string(),
        _ => return info,
    };
    let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    if let Some(d) = v["format"]["duration"]
        .as_str()
        .and_then(|s| s.parse::<f64>().ok())
    {
        info.duration_us = (d * 1_000_000.0) as u64;
    }
    if let Some(streams) = v["streams"].as_array() {
        for s in streams {
            match s["codec_type"].as_str() {
                Some("video") if !info.has_video => {
                    // Attached pictures (album art) report as video;
                    // keep the first, codecs still tell the truth.
                    info.has_video = true;
                    info.video_codec = s["codec_name"].as_str().unwrap_or("").to_string();
                    info.width = s["width"].as_u64().unwrap_or(0) as u32;
                    info.height = s["height"].as_u64().unwrap_or(0) as u32;
                }
                Some("audio") if !info.has_audio => {
                    info.has_audio = true;
                    info.audio_codec = s["codec_name"].as_str().unwrap_or("").to_string();
                }
                _ => {}
            }
        }
    }
    info
}

#[tauri::command]
async fn probe_files(paths: Vec<String>) -> Vec<ProbeInfo> {
    tauri::async_runtime::spawn_blocking(move || {
        // Parallel probing, bounded.
        let results: Arc<Mutex<Vec<Option<ProbeInfo>>>> =
            Arc::new(Mutex::new(vec![None; paths.len()]));
        let next = Arc::new(AtomicUsize::new(0));
        let paths = Arc::new(paths);
        let workers = paths.len().clamp(1, 8);
        let mut handles = Vec::new();
        for _ in 0..workers {
            let (results, next, paths) = (results.clone(), next.clone(), paths.clone());
            handles.push(std::thread::spawn(move || loop {
                let i = next.fetch_add(1, Ordering::SeqCst);
                if i >= paths.len() {
                    break;
                }
                let info = probe_one(&paths[i]);
                results.lock().unwrap()[i] = Some(info);
            }));
        }
        for h in handles {
            let _ = h.join();
        }
        let guard = results.lock().unwrap();
        guard
            .iter()
            .map(|o| o.clone().unwrap_or_default())
            .collect()
    })
    .await
    .unwrap_or_default()
}

/* ---------- plan / convert ---------- */

#[tauri::command]
fn plan_convert(inputs: Vec<JobInput>, out_dir: String, options: Options) -> Vec<PlanItem> {
    plan_jobs(&inputs, &out_dir, &options)
}

#[derive(Serialize, Clone)]
struct Progress {
    /// start / progress / file-done / file-failed / done
    phase: String,
    /// Index in the whole list (row identity).
    index: usize,
    total: usize,
    input: String,
    output: String,
    percent: Option<f64>,
    overall_percent: f64,
    /// ffmpeg speed, times realtime (0 = unknown).
    speed: f64,
    elapsed_sec: f64,
    /// Estimated seconds left for this file (-1 = unknown).
    eta_sec: f64,
    out_bytes: u64,
    /// How many files are converting right now.
    active: usize,
    message: String,
}

#[derive(Serialize, Clone)]
struct FileResult {
    input: String,
    output: String,
    /// done / failed / skipped / cancelled
    status: String,
    reason: String,
    size: u64,
}

struct Ctx {
    app: tauri::AppHandle,
    cancel: Arc<AtomicBool>,
    cancelled: Arc<Mutex<HashSet<usize>>>,
    /// Per-row percent (ready rows only contribute), for overall.
    percents: Arc<Mutex<Vec<f64>>>,
    total_ready: usize,
    active: Arc<AtomicUsize>,
}

impl Ctx {
    fn overall(&self) -> f64 {
        if self.total_ready == 0 {
            return 100.0;
        }
        let sum: f64 = self.percents.lock().unwrap().iter().sum();
        (sum / self.total_ready as f64).clamp(0.0, 100.0)
    }
    fn emit(&self, mut p: Progress) {
        p.overall_percent = self.overall();
        p.active = self.active.load(Ordering::SeqCst);
        let _ = self.app.emit("convert-progress", p);
    }
    fn is_cancelled(&self, index: usize) -> bool {
        self.cancel.load(Ordering::SeqCst) || self.cancelled.lock().unwrap().contains(&index)
    }
}

/// Run one ffmpeg argv, emitting progress. Returns (ok, reason).
#[allow(clippy::too_many_arguments)]
fn run_ffmpeg(
    ctx: &Ctx,
    index: usize,
    item: &PlanItem,
    args: &[String],
    total_us: u64,
    tag: &str,
) -> (bool, String, bool) {
    let err_path = std::env::temp_dir().join(format!(
        "omaconvert-{}-{}-{}.log",
        std::process::id(),
        index,
        tag
    ));
    let err_file = match std::fs::File::create(&err_path) {
        Ok(f) => f,
        Err(e) => return (false, format!("Cannot create temp log: {e}"), false),
    };
    let mut child = match Command::new("ffmpeg")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(err_file)
        .spawn()
    {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return (
                false,
                format!(
                    "ffmpeg is not installed. Install: {}",
                    install_hint("ffmpeg")
                ),
                false,
            )
        }
        Err(e) => return (false, format!("Cannot start ffmpeg: {e}"), false),
    };
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    if let Some(stdout) = child.stdout.take() {
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                match line {
                    Ok(l) => {
                        if tx.send(l).is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        });
    }
    let started = Instant::now();
    let mut last_emit = Instant::now() - Duration::from_millis(500);
    let mut done_us = 0u64;
    let mut speed = 0.0f64;
    let mut out_bytes = 0u64;
    let mut cancelled = false;
    loop {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(line) => {
                if let Some(us) = parse_progress_us(&line) {
                    done_us = us;
                }
                if let Some(s) = parse_progress_speed(&line) {
                    speed = s;
                }
                if let Some(b) = parse_progress_size(&line) {
                    out_bytes = b;
                }
                if last_emit.elapsed() >= Duration::from_millis(200) {
                    last_emit = Instant::now();
                    let pct = percent(done_us, total_us);
                    if let Some(p) = pct {
                        let mut percents = ctx.percents.lock().unwrap();
                        if index < percents.len() {
                            percents[index] = p;
                        }
                    }
                    let elapsed = started.elapsed().as_secs_f64();
                    let eta = match pct {
                        Some(p) if p > 1.0 && p < 100.0 => elapsed * (100.0 - p) / p,
                        _ => -1.0,
                    };
                    ctx.emit(Progress {
                        phase: "progress".into(),
                        index,
                        total: ctx.total_ready,
                        input: item.input.clone(),
                        output: item.output.clone(),
                        percent: pct,
                        overall_percent: 0.0,
                        speed,
                        elapsed_sec: elapsed,
                        eta_sec: eta,
                        out_bytes,
                        active: 0,
                        message: String::new(),
                    });
                }
            }
            Err(_) => {}
        }
        if ctx.is_cancelled(index) {
            cancelled = true;
            let _ = child.kill();
            break;
        }
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => continue,
            Err(e) => return (false, format!("ffmpeg wait failed: {e}"), false),
        }
    }
    let status = child.wait().ok();
    let stderr = std::fs::read_to_string(&err_path).unwrap_or_default();
    let _ = std::fs::remove_file(&err_path);
    if cancelled {
        return (false, "Cancelled — partial output removed".into(), true);
    }
    if status.map(|s| s.success()).unwrap_or(false) {
        (true, String::new(), false)
    } else {
        let reason = tail_error(&stderr);
        (
            false,
            if reason.is_empty() {
                "ffmpeg failed without a message".into()
            } else {
                reason
            },
            false,
        )
    }
}

fn convert_one(
    ctx: &Ctx,
    index: usize,
    item: &PlanItem,
    job: &JobInput,
    options: &Options,
) -> FileResult {
    let fail = |reason: String, status: &str| FileResult {
        input: item.input.clone(),
        output: item.output.clone(),
        status: status.into(),
        reason,
        size: 0,
    };
    if let Some(parent) = PathBuf::from(&item.output).parent() {
        if let Err(e) = std::fs::create_dir_all(parent) {
            return fail(format!("Cannot create output folder: {e}"), "failed");
        }
    }
    let eff = effective_options(options, Some(job));
    let probe = if item.kind == "image" {
        None
    } else {
        Some(probe_one(&item.input))
    };
    let total_us = match eff.trim_duration() {
        Some(d) => (d * 1_000_000.0) as u64,
        None => probe
            .as_ref()
            .map(|p| {
                p.duration_us
                    .saturating_sub((eff.trim_start * 1_000_000.0) as u64)
            })
            .unwrap_or(0),
    };
    let args = ffmpeg_args_probe(
        &item.input,
        &item.output,
        &item.kind,
        &item.target,
        &eff,
        probe.as_ref(),
    );
    let used_gpu = eff.gpu != "off"
        && args
            .iter()
            .any(|a| a.contains("vaapi") || a.contains("nvenc") || a.contains("qsv"));
    let (ok, reason, cancelled) = run_ffmpeg(ctx, index, item, &args, total_us, "a");
    if cancelled {
        let _ = std::fs::remove_file(&item.output);
        return fail(reason, "cancelled");
    }
    if ok {
        let size = std::fs::metadata(&item.output)
            .map(|m| m.len())
            .unwrap_or(0);
        if size > 0 {
            return FileResult {
                input: item.input.clone(),
                output: item.output.clone(),
                status: "done".into(),
                reason: String::new(),
                size,
            };
        }
    }
    // GPU attempt failed: retry once on CPU before giving up.
    let _ = std::fs::remove_file(&item.output);
    if used_gpu && !ctx.is_cancelled(index) {
        let mut cpu = eff.clone();
        cpu.gpu = "off".into();
        let args = ffmpeg_args_probe(
            &item.input,
            &item.output,
            &item.kind,
            &item.target,
            &cpu,
            probe.as_ref(),
        );
        let (ok2, reason2, cancelled2) = run_ffmpeg(ctx, index, item, &args, total_us, "cpu");
        if cancelled2 {
            let _ = std::fs::remove_file(&item.output);
            return fail(reason2, "cancelled");
        }
        if ok2 {
            let size = std::fs::metadata(&item.output)
                .map(|m| m.len())
                .unwrap_or(0);
            if size > 0 {
                return FileResult {
                    input: item.input.clone(),
                    output: item.output.clone(),
                    status: "done".into(),
                    reason: "GPU failed, converted on CPU".into(),
                    size,
                };
            }
        }
        let _ = std::fs::remove_file(&item.output);
        return fail(reason2, "failed");
    }
    fail(reason, "failed")
}

#[tauri::command]
async fn convert_batch(
    app: tauri::AppHandle,
    state: tauri::State<'_, Arc<AppState>>,
    inputs: Vec<JobInput>,
    out_dir: String,
    options: Options,
) -> Result<Vec<FileResult>, String> {
    if state.running.swap(true, Ordering::SeqCst) {
        return Err("A conversion is already running".into());
    }
    state.cancel.store(false, Ordering::SeqCst);
    state.cancelled.lock().unwrap().clear();
    let cancel = state.cancel.clone();
    let cancelled = state.cancelled.clone();
    let running = state.running.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let options = resolve_gpu(&options);
        let items = plan_jobs(&inputs, &out_dir, &options);
        let ready: Vec<usize> = items
            .iter()
            .enumerate()
            .filter(|(_, i)| i.status == "ready")
            .map(|(i, _)| i)
            .collect();
        let total_ready = ready.len();
        let ctx = Arc::new(Ctx {
            app,
            cancel,
            cancelled,
            percents: Arc::new(Mutex::new(vec![0.0; items.len()])),
            total_ready,
            active: Arc::new(AtomicUsize::new(0)),
        });
        let results: Arc<Mutex<Vec<Option<FileResult>>>> =
            Arc::new(Mutex::new(vec![None; items.len()]));
        for (i, item) in items.iter().enumerate() {
            if item.status != "ready" {
                results.lock().unwrap()[i] = Some(FileResult {
                    input: item.input.clone(),
                    output: String::new(),
                    status: "skipped".into(),
                    reason: item.reason.clone(),
                    size: 0,
                });
            }
        }
        let workers = (options.concurrency as usize).clamp(1, 16);
        let ready_ref = &ready;
        let items_ref = &items;
        let inputs_ref = &inputs;
        let options_ref = &options;
        let ctx_ref = &ctx;
        let results_ref = &results;
        run_parallel(ready.len(), workers, |slot| {
            let index = ready_ref[slot];
            let item = &items_ref[index];
            if ctx_ref.is_cancelled(index) {
                results_ref.lock().unwrap()[index] = Some(FileResult {
                    input: item.input.clone(),
                    output: item.output.clone(),
                    status: "cancelled".into(),
                    reason: "Cancelled before it started".into(),
                    size: 0,
                });
                ctx_ref.percents.lock().unwrap()[index] = 100.0;
                return;
            }
            ctx_ref.active.fetch_add(1, Ordering::SeqCst);
            ctx_ref.emit(Progress {
                phase: "start".into(),
                index,
                total: ctx_ref.total_ready,
                input: item.input.clone(),
                output: item.output.clone(),
                percent: Some(0.0),
                overall_percent: 0.0,
                speed: 0.0,
                elapsed_sec: 0.0,
                eta_sec: -1.0,
                out_bytes: 0,
                active: 0,
                message: String::new(),
            });
            let r = convert_one(ctx_ref, index, item, &inputs_ref[index], options_ref);
            ctx_ref.active.fetch_sub(1, Ordering::SeqCst);
            ctx_ref.percents.lock().unwrap()[index] = 100.0;
            ctx_ref.emit(Progress {
                phase: if r.status == "done" {
                    "file-done".into()
                } else {
                    "file-failed".into()
                },
                index,
                total: ctx_ref.total_ready,
                input: r.input.clone(),
                output: r.output.clone(),
                percent: if r.status == "done" {
                    Some(100.0)
                } else {
                    None
                },
                overall_percent: 0.0,
                speed: 0.0,
                elapsed_sec: 0.0,
                eta_sec: 0.0,
                out_bytes: r.size,
                active: 0,
                message: r.reason.clone(),
            });
            results_ref.lock().unwrap()[index] = Some(r);
        });
        ctx.emit(Progress {
            phase: "done".into(),
            index: total_ready,
            total: total_ready,
            input: String::new(),
            output: String::new(),
            percent: Some(100.0),
            overall_percent: 100.0,
            speed: 0.0,
            elapsed_sec: 0.0,
            eta_sec: 0.0,
            out_bytes: 0,
            active: 0,
            message: String::new(),
        });
        let guard = results.lock().unwrap();
        guard
            .iter()
            .map(|r| {
                r.clone().unwrap_or(FileResult {
                    input: String::new(),
                    output: String::new(),
                    status: "failed".into(),
                    reason: "Internal: no result".into(),
                    size: 0,
                })
            })
            .collect::<Vec<_>>()
    })
    .await
    .map_err(|e| e.to_string());
    running.store(false, Ordering::SeqCst);
    result
}

/// Merge the listed files (same kind) into one output. Tries stream
/// copy first, falls back to re-encode. Output is numbered, never
/// overwritten.
#[tauri::command]
async fn merge_files(
    app: tauri::AppHandle,
    state: tauri::State<'_, Arc<AppState>>,
    inputs: Vec<JobInput>,
    out_dir: String,
    options: Options,
) -> Result<FileResult, String> {
    if inputs.len() < 2 {
        return Err("Merge needs at least 2 files".into());
    }
    if state.running.swap(true, Ordering::SeqCst) {
        return Err("A conversion is already running".into());
    }
    state.cancel.store(false, Ordering::SeqCst);
    state.cancelled.lock().unwrap().clear();
    let cancel = state.cancel.clone();
    let cancelled = state.cancelled.clone();
    let running = state.running.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let options = resolve_gpu(&options).normalized();
        let first = expand(&inputs[0].path);
        let kind = kind_of(&inputs[0].path).unwrap_or("video").to_string();
        if kind == "image" {
            return Err("Images cannot be merged".into());
        }
        for job in &inputs {
            if kind_of(&job.path).unwrap_or("") != kind {
                return Err("Merge needs files of the same kind".into());
            }
            if !expand(&job.path).is_file() {
                return Err(format!("File not found: {}", job.path));
            }
        }
        let mut target = options.target_for(&kind);
        if kind == "video" && omaconvert_core::EXTRACT_TARGETS.contains(&target.as_str()) {
            target = "mp4".into();
        }
        if target == "gif" {
            target = "mp4".into();
        }
        let dir = if out_dir.trim().is_empty() {
            first
                .parent()
                .map(|p| p.to_path_buf())
                .unwrap_or_else(|| PathBuf::from("."))
        } else {
            expand(&out_dir)
        };
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let stem = first
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "merged".into());
        let mut candidate = dir.join(format!("{stem}-merged.{target}"));
        let mut n = 2u32;
        while candidate.exists() {
            candidate = dir.join(format!("{stem}-merged ({n}).{target}"));
            n += 1;
        }
        let output = candidate.display().to_string();
        let list_path =
            std::env::temp_dir().join(format!("omaconvert-merge-{}.txt", std::process::id()));
        let list_text = inputs
            .iter()
            .map(|j| concat_list_line(&expand(&j.path).display().to_string()))
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::write(&list_path, list_text).map_err(|e| e.to_string())?;
        let total_us: u64 = inputs.iter().map(|j| probe_one(&j.path).duration_us).sum();
        let item = PlanItem {
            input: inputs[0].path.clone(),
            output: output.clone(),
            kind: kind.clone(),
            target: target.clone(),
            size: 0,
            status: "ready".into(),
            renamed: false,
            reason: String::new(),
            rel_dir: String::new(),
        };
        let ctx = Ctx {
            app,
            cancel,
            cancelled,
            percents: Arc::new(Mutex::new(vec![0.0; 1])),
            total_ready: 1,
            active: Arc::new(AtomicUsize::new(1)),
        };
        ctx.emit(Progress {
            phase: "start".into(),
            index: 0,
            total: 1,
            input: item.input.clone(),
            output: output.clone(),
            percent: Some(0.0),
            overall_percent: 0.0,
            speed: 0.0,
            elapsed_sec: 0.0,
            eta_sec: -1.0,
            out_bytes: 0,
            active: 1,
            message: format!("Merging {} files", inputs.len()),
        });
        let mut last_reason = String::new();
        for copy in [true, false] {
            if ctx.is_cancelled(0) {
                break;
            }
            let args = merge_args(
                &list_path.display().to_string(),
                &output,
                &kind,
                &target,
                &options,
                copy,
            );
            let (ok, reason, cancelled) = run_ffmpeg(
                &ctx,
                0,
                &item,
                &args,
                total_us,
                if copy { "merge-copy" } else { "merge-re" },
            );
            if cancelled {
                let _ = std::fs::remove_file(&output);
                let _ = std::fs::remove_file(&list_path);
                return Ok(FileResult {
                    input: item.input.clone(),
                    output,
                    status: "cancelled".into(),
                    reason,
                    size: 0,
                });
            }
            if ok {
                let size = std::fs::metadata(&output).map(|m| m.len()).unwrap_or(0);
                if size > 0 {
                    let _ = std::fs::remove_file(&list_path);
                    ctx.percents.lock().unwrap()[0] = 100.0;
                    ctx.emit(Progress {
                        phase: "done".into(),
                        index: 1,
                        total: 1,
                        input: String::new(),
                        output: output.clone(),
                        percent: Some(100.0),
                        overall_percent: 100.0,
                        speed: 0.0,
                        elapsed_sec: 0.0,
                        eta_sec: 0.0,
                        out_bytes: size,
                        active: 0,
                        message: String::new(),
                    });
                    return Ok(FileResult {
                        input: item.input.clone(),
                        output,
                        status: "done".into(),
                        reason: if copy {
                            String::new()
                        } else {
                            "Stream copy failed, merged by re-encoding".into()
                        },
                        size,
                    });
                }
            }
            last_reason = reason;
            let _ = std::fs::remove_file(&output);
        }
        let _ = std::fs::remove_file(&list_path);
        Ok(FileResult {
            input: item.input.clone(),
            output,
            status: "failed".into(),
            reason: last_reason,
            size: 0,
        })
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);
    running.store(false, Ordering::SeqCst);
    result
}

#[tauri::command]
fn cancel_convert(state: tauri::State<'_, Arc<AppState>>) {
    state.cancel.store(true, Ordering::SeqCst);
}

#[tauri::command]
fn cancel_one(state: tauri::State<'_, Arc<AppState>>, index: usize) {
    state.cancelled.lock().unwrap().insert(index);
}

#[tauri::command]
fn open_folder(path: String) -> Result<(), String> {
    let p = expand(&path);
    let dir = if p.is_dir() {
        p
    } else {
        p.parent().map(|d| d.to_path_buf()).unwrap_or_else(home_dir)
    };
    Command::new("xdg-open")
        .arg(&dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("xdg-open: {e}"))
}

#[tauri::command]
fn quit_app(app: tauri::AppHandle) {
    app.exit(0);
}

pub fn run() {
    let initial_paths: Vec<String> = std::env::args()
        .skip(1)
        .filter(|a| !a.starts_with('-'))
        .filter(|a| PathBuf::from(a).is_file())
        .collect();
    let state = Arc::new(AppState {
        cancel: Arc::new(AtomicBool::new(false)),
        cancelled: Arc::new(Mutex::new(HashSet::new())),
        running: Arc::new(AtomicBool::new(false)),
        initial_paths,
    });
    tauri::Builder::default()
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            load_settings,
            save_settings,
            memory_usage,
            home,
            initial_files,
            ffmpeg_status,
            gpu_status,
            pick_files,
            pick_folder,
            scan_folder,
            probe_files,
            plan_convert,
            convert_batch,
            merge_files,
            cancel_convert,
            cancel_one,
            open_folder,
            quit_app
        ])
        .run(tauri::generate_context!())
        .expect("error while running OMA-Convert");
}
