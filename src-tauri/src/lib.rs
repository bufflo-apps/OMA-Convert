// OMA-Convert v1 - image/audio/video converter (Format Factory-style core).
// Nothing converts automatically: adding files only builds a preview
// plan, and conversion starts from the Convert button after a
// preview + confirm. Outputs are numbered ("name (2).ext") instead of
// overwriting, and ffmpeg also runs with -n as a second guard.
use omaconvert_core::{expand, ffmpeg_args, home_dir, parse_progress_us, percent, plan, tail_error, Options, PlanItem};
use serde::Serialize;
use serde_json::Value;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::Duration;
use tauri::Emitter;

struct AppState {
    cancel: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
    /// Media files passed on the command line (file manager "Open With").
    /// They are only listed for preview; nothing converts by itself.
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

/// Own process RSS in MB (Linux /proc), for the version-corner display.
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

/// Multi-file open picker via kdialog (KDE) or zenity. Empty = cancelled.
#[tauri::command]
async fn pick_files(current: String) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let start = picker_start(&current);
        if which("kdialog") {
            return match run_cmd(&[
                "kdialog".into(),
                "--getopenfilename".into(),
                start,
                "*.png *.jpg *.jpeg *.webp *.bmp *.gif *.mp3 *.wav *.ogg *.flac *.m4a *.aac *.opus *.mp4 *.webm *.mkv *.mov *.avi *.m4v *.mpg *.mpeg *.wmv|Media files".into(),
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

/// Output-folder picker. None = cancelled.
#[tauri::command]
async fn pick_folder(current: String) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let start = picker_start(&current);
        if which("kdialog") {
            return match run_cmd(&[
                "kdialog".into(),
                "--getexistingdirectory".into(),
                start,
            ]) {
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

/// Preview plan only — reads names/sizes, converts nothing.
#[tauri::command]
fn plan_convert(inputs: Vec<String>, out_dir: String, options: Options) -> Vec<PlanItem> {
    plan(&inputs, &out_dir, &options)
}

#[derive(Serialize, Clone)]
struct Progress {
    /// start / progress / file-done / file-failed / done
    phase: String,
    index: usize,
    total: usize,
    input: String,
    output: String,
    /// Current-file percent; None = unknown (indeterminate bar).
    percent: Option<f64>,
    overall_percent: f64,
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

fn probe_duration_us(path: &str) -> u64 {
    if !which("ffprobe") {
        return 0;
    }
    Command::new("ffprobe")
        .args([
            "-v", "error", "-show_entries", "format=duration",
            "-of", "default=noprint_wrappers=1:nokey=1", path,
        ])
        .output()
        .ok()
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .trim()
                .parse::<f64>()
                .ok()
        })
        .map(|sec| (sec * 1_000_000.0) as u64)
        .unwrap_or(0)
}

/// Run one ffmpeg conversion. Emits progress; on cancel/failure the
/// partial output (which did not exist before — plan numbered it)
/// is removed so a half file is never mistaken for a result.
fn convert_one(
    app: &tauri::AppHandle,
    cancel: &Arc<AtomicBool>,
    item: &PlanItem,
    options: &Options,
    index: usize,
    total: usize,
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
    let total_us = if item.kind == "image" {
        0
    } else {
        probe_duration_us(&item.input)
    };
    let args = ffmpeg_args(&item.input, &item.output, &item.kind, &item.target, options);
    // stderr goes to a temp file so the failure reason survives
    // without blocking on a pipe.
    let err_path = std::env::temp_dir().join(format!(
        "omaconvert-{}-{}.log",
        std::process::id(),
        index
    ));
    let err_file = match std::fs::File::create(&err_path) {
        Ok(f) => f,
        Err(e) => return fail(format!("Cannot create temp log: {e}"), "failed"),
    };
    let mut child = match Command::new("ffmpeg")
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(err_file)
        .spawn()
    {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return fail(
                format!("ffmpeg is not installed. Install: {}", install_hint("ffmpeg")),
                "failed",
            )
        }
        Err(e) => return fail(format!("Cannot start ffmpeg: {e}"), "failed"),
    };
    let (tx, rx) = mpsc::channel::<String>();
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
    let mut cancelled = false;
    loop {
        match rx.recv_timeout(Duration::from_millis(120)) {
            Ok(line) => {
                if let Some(done_us) = parse_progress_us(&line) {
                    let pct = percent(done_us, total_us);
                    let frac = pct.map(|p| p / 100.0).unwrap_or(0.0);
                    let _ = app.emit(
                        "convert-progress",
                        Progress {
                            phase: "progress".into(),
                            index,
                            total,
                            input: item.input.clone(),
                            output: item.output.clone(),
                            percent: pct,
                            overall_percent: ((index as f64 + frac) / total.max(1) as f64)
                                * 100.0,
                            message: String::new(),
                        },
                    );
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {}
        }
        if cancel.load(Ordering::SeqCst) {
            cancelled = true;
            let _ = child.kill();
            break;
        }
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => continue,
            Err(e) => return fail(format!("ffmpeg wait failed: {e}"), "failed"),
        }
    }
    let status = child.wait().ok();
    let stderr = std::fs::read_to_string(&err_path).unwrap_or_default();
    let _ = std::fs::remove_file(&err_path);
    let out_size = std::fs::metadata(&item.output).map(|m| m.len()).unwrap_or(0);
    if cancelled {
        if out_size > 0 || PathBuf::from(&item.output).exists() {
            let _ = std::fs::remove_file(&item.output);
        }
        return fail("Cancelled — partial output removed".into(), "cancelled");
    }
    if status.map(|s| s.success()).unwrap_or(false) && out_size > 0 {
        return FileResult {
            input: item.input.clone(),
            output: item.output.clone(),
            status: "done".into(),
            reason: String::new(),
            size: out_size,
        };
    }
    // Failure: drop the partial/empty output we just created.
    if PathBuf::from(&item.output).exists() {
        let _ = std::fs::remove_file(&item.output);
    }
    let reason = tail_error(&stderr);
    fail(
        if reason.is_empty() {
            "ffmpeg failed without a message".into()
        } else {
            reason
        },
        "failed",
    )
}

/// Convert the whole batch (button only, after preview + confirm in
/// the UI). The plan is rebuilt here so output paths are never taken
/// on trust from the frontend.
#[tauri::command]
async fn convert_batch(
    app: tauri::AppHandle,
    state: tauri::State<'_, Arc<AppState>>,
    inputs: Vec<String>,
    out_dir: String,
    options: Options,
) -> Result<Vec<FileResult>, String> {
    if state.running.swap(true, Ordering::SeqCst) {
        return Err("A conversion is already running".into());
    }
    state.cancel.store(false, Ordering::SeqCst);
    let cancel = state.cancel.clone();
    let running = state.running.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let items = plan(&inputs, &out_dir, &options);
        let total = items.iter().filter(|i| i.status == "ready").count();
        let mut results: Vec<FileResult> = Vec::new();
        let mut ready_index = 0usize;
        for item in &items {
            if item.status != "ready" {
                results.push(FileResult {
                    input: item.input.clone(),
                    output: String::new(),
                    status: "skipped".into(),
                    reason: item.reason.clone(),
                    size: 0,
                });
                continue;
            }
            if cancel.load(Ordering::SeqCst) {
                results.push(FileResult {
                    input: item.input.clone(),
                    output: item.output.clone(),
                    status: "cancelled".into(),
                    reason: "Cancelled before it started".into(),
                    size: 0,
                });
                ready_index += 1;
                continue;
            }
            let _ = app.emit(
                "convert-progress",
                Progress {
                    phase: "start".into(),
                    index: ready_index,
                    total,
                    input: item.input.clone(),
                    output: item.output.clone(),
                    percent: None,
                    overall_percent: (ready_index as f64 / total.max(1) as f64) * 100.0,
                    message: String::new(),
                },
            );
            let r = convert_one(&app, &cancel, item, &options, ready_index, total);
            let _ = app.emit(
                "convert-progress",
                Progress {
                    phase: if r.status == "done" {
                        "file-done".into()
                    } else {
                        "file-failed".into()
                    },
                    index: ready_index,
                    total,
                    input: r.input.clone(),
                    output: r.output.clone(),
                    percent: if r.status == "done" { Some(100.0) } else { None },
                    overall_percent: ((ready_index + 1) as f64 / total.max(1) as f64) * 100.0,
                    message: r.reason.clone(),
                },
            );
            results.push(r);
            ready_index += 1;
        }
        let _ = app.emit(
            "convert-progress",
            Progress {
                phase: "done".into(),
                index: total,
                total,
                input: String::new(),
                output: String::new(),
                percent: Some(100.0),
                overall_percent: 100.0,
                message: String::new(),
            },
        );
        results
    })
    .await
    .map_err(|e| e.to_string());
    running.store(false, Ordering::SeqCst);
    result
}

#[tauri::command]
fn cancel_convert(state: tauri::State<'_, Arc<AppState>>) {
    state.cancel.store(true, Ordering::SeqCst);
}

/// Open a folder in the file manager (button only).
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
            pick_files,
            pick_folder,
            plan_convert,
            convert_batch,
            cancel_convert,
            open_folder,
            quit_app
        ])
        .run(tauri::generate_context!())
        .expect("error while running OMA-Convert");
}
