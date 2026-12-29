use omaconvert_core::*;
use std::fs;
use std::path::PathBuf;

fn tmpdir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("omaconvert-test-{}-{}", std::process::id(), tag));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn touch(dir: &PathBuf, name: &str) -> String {
    let p = dir.join(name);
    fs::write(&p, b"x").unwrap();
    p.display().to_string()
}

#[test]
fn kind_detection() {
    assert_eq!(kind_of("/a/photo.JPG"), Some("image"));
    assert_eq!(kind_of("/a/pic.webp"), Some("image"));
    assert_eq!(kind_of("/a/song.flac"), Some("audio"));
    assert_eq!(kind_of("/a/voice.m4a"), Some("audio"));
    assert_eq!(kind_of("/a/movie.mkv"), Some("video"));
    assert_eq!(kind_of("/a/clip.mov"), Some("video"));
    assert_eq!(kind_of("/a/doc.pdf"), None);
    assert_eq!(kind_of("/a/noext"), None);
}

#[test]
fn options_fall_back_to_defaults() {
    let o = Options {
        image_format: "xyz".into(),
        audio_format: "MP3".into(),
        video_format: "zzz".into(),
        video_height: 999,
        quality: "ultra".into(),
        concurrency: 3,
        gpu: "bogus".into(),
        trim_start: 5.0,
        trim_end: 2.0,
        ..Default::default()
    }
    .normalized();
    assert_eq!(o.image_format, "jpg");
    assert_eq!(o.audio_format, "mp3");
    assert_eq!(o.video_format, "mp4");
    assert_eq!(o.video_height, 0);
    assert_eq!(o.quality, "medium");
    assert_eq!(o.concurrency, 2); // nearest allowed, never silently 1
    assert_eq!(o.gpu, "auto");
    assert_eq!(o.trim_end, 0.0); // end <= start means "to the end"
                                 // New formats are accepted, including audio extraction as video target.
    let o2 = Options {
        image_format: "avif".into(),
        audio_format: "opus".into(),
        video_format: "mp3".into(),
        ..Default::default()
    }
    .normalized();
    assert_eq!(o2.image_format, "avif");
    assert_eq!(o2.audio_format, "opus");
    assert_eq!(o2.video_format, "mp3");
}

#[test]
fn plan_same_folder_and_numbering() {
    let dir = tmpdir("plan");
    let png = touch(&dir, "photo.png");
    // photo.jpg already exists -> output must be numbered, not overwritten.
    touch(&dir, "photo.jpg");
    let items = plan(&[png], "", &Options::default());
    assert_eq!(items[0].status, "ready");
    assert!(items[0].renamed);
    assert!(
        items[0].output.ends_with("photo (2).jpg"),
        "{}",
        items[0].output
    );
}

#[test]
fn plan_same_format_never_overwrites_input() {
    let dir = tmpdir("same");
    let mp3 = touch(&dir, "song.mp3");
    let items = plan(&[mp3.clone()], "", &Options::default());
    assert_eq!(items[0].status, "ready");
    assert_ne!(items[0].output, mp3);
    assert!(items[0].output.ends_with("song (2).mp3"));
}

#[test]
fn plan_batch_duplicates_get_numbered() {
    let dir = tmpdir("dup");
    let a = touch(&dir, "a.png");
    let sub = dir.join("sub");
    fs::create_dir_all(&sub).unwrap();
    let b = touch(&sub, "a.bmp");
    let out = dir.join("out");
    let items = plan(&[a, b], &out.display().to_string(), &Options::default());
    assert!(items[0].output.ends_with("out/a.jpg"));
    assert!(items[1].output.ends_with("out/a (2).jpg"));
    assert!(items[1].renamed);
}

#[test]
fn plan_missing_and_unsupported() {
    let dir = tmpdir("bad");
    let pdf = touch(&dir, "doc.pdf");
    let items = plan(
        &[pdf, dir.join("nope.mp3").display().to_string()],
        "",
        &Options::default(),
    );
    assert_eq!(items[0].status, "unsupported");
    assert_eq!(items[1].status, "missing");
    assert!(items.iter().all(|i| i.output.is_empty()));
}

#[test]
fn ffmpeg_args_per_kind() {
    let o = Options::default();
    let img = ffmpeg_args("in.png", "out.jpg", "image", "jpg", &o);
    assert!(img.contains(&"-n".to_string())); // never overwrite
    assert!(img.windows(2).any(|w| w == ["-q:v", "5"]));
    assert_eq!(img.last().unwrap(), "out.jpg");

    let aud = ffmpeg_args("in.wav", "out.mp3", "audio", "mp3", &o);
    assert!(aud.contains(&"libmp3lame".to_string()));
    assert!(aud.windows(2).any(|w| w == ["-b:a", "192k"]));

    let vid = ffmpeg_args(
        "in.mov",
        "out.mp4",
        "video",
        "mp4",
        &Options {
            video_height: 720,
            quality: "small".into(),
            ..Default::default()
        },
    );
    assert!(vid.contains(&"libx264".to_string()));
    assert!(vid.windows(2).any(|w| w == ["-crf", "28"]));
    assert!(vid.iter().any(|a| a.contains("ih,720")));

    let webm = ffmpeg_args("in.mp4", "out.webm", "video", "webm", &o);
    assert!(webm.contains(&"libvpx-vp9".to_string()));
    assert!(webm.contains(&"libopus".to_string()));
    // No height picked -> no scale filter.
    assert!(!webm.contains(&"-vf".to_string()));
}

#[test]
fn progress_parsing() {
    assert_eq!(parse_progress_us("out_time_us=1500000"), Some(1_500_000));
    assert_eq!(parse_progress_us("out_time_ms=1500000"), Some(1_500_000));
    assert_eq!(parse_progress_us("frame=42"), None);
    assert_eq!(parse_progress_us("progress=end"), None);
    assert_eq!(percent(500_000, 1_000_000), Some(50.0));
    assert_eq!(percent(2_000_000, 1_000_000), Some(100.0));
    assert_eq!(percent(10, 0), None);
}

#[test]
fn error_tail_and_bytes() {
    assert_eq!(tail_error("a\n\nb\nc\nd\n"), "b / c / d");
    assert_eq!(human_bytes(0), "0 B");
    assert_eq!(human_bytes(1536), "1.5 KB");
    assert_eq!(human_bytes(5 * 1024 * 1024), "5.0 MB");
}

#[test]
fn new_format_args() {
    let o = Options::default();
    for (kind, target, needle) in [
        ("image", "avif", "libaom-av1"),
        ("image", "tiff", "tiff"),
        ("image", "gif", "gif"),
        ("image", "ico", "min(256,iw)"),
        ("audio", "opus", "libopus"),
        ("audio", "aac", "aac"),
        ("video", "mov", "libx264"),
        ("video", "avi", "mpeg4"),
        ("video", "gif", "palettegen"),
        ("video", "mp3", "libmp3lame"), // audio extraction
    ] {
        let args = ffmpeg_args("in.x", &format!("out.{target}"), kind, target, &o);
        assert!(
            args.iter().any(|a| a.contains(needle)),
            "{kind}->{target} missing {needle}: {args:?}"
        );
        assert_eq!(args.last().unwrap(), &format!("out.{target}"));
    }
    // Extraction drops video.
    let ex = ffmpeg_args("in.mp4", "out.mp3", "video", "mp3", &o);
    assert!(ex.contains(&"-vn".to_string()));
}

#[test]
fn stream_copy_decision() {
    let probe = ProbeInfo {
        duration_us: 10_000_000,
        video_codec: "h264".into(),
        audio_codec: "aac".into(),
        width: 1280,
        height: 720,
        has_audio: true,
        has_video: true,
    };
    let o = Options::default();
    assert!(can_stream_copy("video", "mp4", &o, Some(&probe)));
    assert!(can_stream_copy("video", "mkv", &o, Some(&probe)));
    assert!(can_stream_copy("video", "m4a", &o, Some(&probe))); // extract copy
    assert!(!can_stream_copy("video", "webm", &o, Some(&probe)));
    // Resize or target size forces re-encode.
    let resized = Options {
        video_height: 480,
        ..Default::default()
    };
    assert!(!can_stream_copy("video", "mp4", &resized, Some(&probe)));
    let sized = Options {
        target_size_mb: 5.0,
        ..Default::default()
    };
    assert!(!can_stream_copy("video", "mp4", &sized, Some(&probe)));
    // Disabled or unknown probe -> re-encode.
    let off = Options {
        stream_copy: false,
        ..Default::default()
    };
    assert!(!can_stream_copy("video", "mp4", &off, Some(&probe)));
    assert!(!can_stream_copy("video", "mp4", &o, None));
    // Args actually copy.
    let args = ffmpeg_args_probe("in.mkv", "out.mp4", "video", "mp4", &o, Some(&probe));
    assert!(args.windows(2).any(|w| w == ["-c", "copy"]), "{args:?}");
}

#[test]
fn gpu_and_trim_and_target_size_args() {
    let probe = ProbeInfo {
        duration_us: 100_000_000,
        video_codec: "vp9".into(),
        audio_codec: "opus".into(),
        width: 1920,
        height: 1080,
        has_audio: true,
        has_video: true,
    };
    for (gpu, enc) in [
        ("vaapi", "h264_vaapi"),
        ("nvenc", "h264_nvenc"),
        ("qsv", "h264_qsv"),
    ] {
        let o = Options {
            gpu: gpu.into(),
            ..Default::default()
        };
        let args = ffmpeg_args_probe("in.webm", "out.mp4", "video", "mp4", &o, Some(&probe));
        assert!(args.contains(&enc.to_string()), "{gpu}: {args:?}");
    }
    let vaapi = ffmpeg_args_probe(
        "in.webm",
        "out.mp4",
        "video",
        "mp4",
        &Options {
            gpu: "vaapi".into(),
            video_height: 720,
            ..Default::default()
        },
        Some(&probe),
    );
    assert!(vaapi
        .windows(2)
        .any(|w| w == ["-vaapi_device", "/dev/dri/renderD128"]));
    assert!(vaapi.iter().any(|a| a.contains("hwupload")));

    // Trim 2s..5s -> -ss 2 before input, -t 3.
    let o = Options {
        trim_start: 2.0,
        trim_end: 5.0,
        ..Default::default()
    };
    let args = ffmpeg_args("in.mp4", "out.mp4", "video", "mp4", &o);
    let ss = args.iter().position(|a| a == "-ss").unwrap();
    let inp = args.iter().position(|a| a == "-i").unwrap();
    assert!(ss < inp);
    assert!(args.windows(2).any(|w| w == ["-t", "3.000"]));

    // Target 10MB over 100s -> ~802kbps total, video ~674k.
    let o = Options {
        target_size_mb: 10.0,
        ..Default::default()
    };
    let (vk, ak) = target_bitrates(&o, Some(&probe)).unwrap();
    assert!((650..=700).contains(&vk), "vk={vk}");
    assert_eq!(ak, 128);
    let args = ffmpeg_args_probe("in.webm", "out.mp4", "video", "mp4", &o, Some(&probe));
    assert!(args.iter().any(|a| a == &format!("{vk}k")), "{args:?}");
}

#[test]
fn plan_per_file_and_structure() {
    let dir = tmpdir("struct");
    let sub = dir.join("album/disc1");
    fs::create_dir_all(&sub).unwrap();
    let a = touch(&sub, "song.wav");
    let out = dir.join("out");
    let job = JobInput {
        path: a,
        rel_dir: "album/disc1".into(),
        target: "opus".into(),
        quality: "high".into(),
        ..Default::default()
    };
    let items = plan_jobs(
        &[job.clone()],
        &out.display().to_string(),
        &Options::default(),
    );
    assert!(
        items[0].output.ends_with("out/album/disc1/song.opus"),
        "{}",
        items[0].output
    );
    assert_eq!(items[0].target, "opus");
    // Structure off -> flat.
    let flat = Options {
        keep_structure: false,
        ..Default::default()
    };
    let items = plan_jobs(&[job], &out.display().to_string(), &flat);
    assert!(
        items[0].output.ends_with("out/song.opus"),
        "{}",
        items[0].output
    );
    // Unsafe rel_dir cannot escape the output folder.
    let evil = JobInput {
        path: touch(&dir, "x.wav"),
        rel_dir: "../../etc".into(),
        ..Default::default()
    };
    let items = plan_jobs(&[evil], &out.display().to_string(), &Options::default());
    assert!(
        items[0].output.contains("out/etc/x.mp3"),
        "{}",
        items[0].output
    );
}

#[test]
fn merge_args_and_progress_fields() {
    let o = Options::default();
    let copy = merge_args("list.txt", "out.mp4", "video", "mp4", &o, true);
    assert!(copy.windows(2).any(|w| w == ["-f", "concat"]));
    assert!(copy.windows(2).any(|w| w == ["-c", "copy"]));
    let re = merge_args("list.txt", "out.mp3", "audio", "mp3", &o, false);
    assert!(re.contains(&"libmp3lame".to_string()));
    assert_eq!(concat_list_line("/a/b'c.mp4"), "file '/a/b'\\''c.mp4'");
    assert_eq!(parse_progress_speed("speed=1.25x"), Some(1.25));
    assert_eq!(parse_progress_speed("speed=N/A"), None);
    assert_eq!(parse_progress_size("total_size=12345"), Some(12345));
}

/// Real conversions with the system ffmpeg (skipped when absent):
/// every new format, audio extraction, trim, stream copy, merge.
#[test]
fn real_ffmpeg_conversions() {
    use std::process::Command;
    if Command::new("ffmpeg").arg("-version").output().is_err() {
        return;
    }
    let dir = tmpdir("real");
    let run = |args: &[String]| {
        let out = Command::new("ffmpeg").args(args).output().unwrap();
        assert!(
            out.status.success(),
            "ffmpeg {args:?}\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    let gen = |args: &[&str]| {
        let out = Command::new("ffmpeg")
            .args(["-hide_banner", "-y"])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "gen {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    let p = |name: &str| dir.join(name).display().to_string();
    gen(&[
        "-f",
        "lavfi",
        "-i",
        "testsrc=size=320x240:rate=10:duration=2",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:duration=2",
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        "-c:a",
        "aac",
        "-shortest",
        &p("clip.mp4"),
    ]);
    gen(&[
        "-f",
        "lavfi",
        "-i",
        "color=c=red:size=200x100",
        "-frames:v",
        "1",
        &p("pic.png"),
    ]);
    gen(&[
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=330:duration=2",
        &p("tone.wav"),
    ]);

    let o = Options::default();
    let probe = ProbeInfo {
        duration_us: 2_000_000,
        video_codec: "h264".into(),
        audio_codec: "aac".into(),
        width: 320,
        height: 240,
        has_audio: true,
        has_video: true,
    };
    let cases: Vec<(String, String, &str, &str, Options, Option<ProbeInfo>)> = vec![
        (
            p("pic.png"),
            p("pic.avif"),
            "image",
            "avif",
            o.clone(),
            None,
        ),
        (
            p("pic.png"),
            p("pic.tiff"),
            "image",
            "tiff",
            o.clone(),
            None,
        ),
        (p("pic.png"), p("pic.gif"), "image", "gif", o.clone(), None),
        (p("pic.png"), p("pic.ico"), "image", "ico", o.clone(), None),
        (
            p("tone.wav"),
            p("tone.opus"),
            "audio",
            "opus",
            o.clone(),
            None,
        ),
        (
            p("tone.wav"),
            p("tone.aac"),
            "audio",
            "aac",
            o.clone(),
            None,
        ),
        (
            p("clip.mp4"),
            p("clip.mov"),
            "video",
            "mov",
            o.clone(),
            Some(probe.clone()),
        ),
        (
            p("clip.mp4"),
            p("clip.avi"),
            "video",
            "avi",
            o.clone(),
            None,
        ),
        (
            p("clip.mp4"),
            p("clip.gif"),
            "video",
            "gif",
            o.clone(),
            None,
        ),
        (
            p("clip.mp4"),
            p("clip.mp3"),
            "video",
            "mp3",
            o.clone(),
            None,
        ),
        (
            p("clip.mp4"),
            p("clip-copy.mkv"),
            "video",
            "mkv",
            o.clone(),
            Some(probe.clone()),
        ),
        (
            p("clip.mp4"),
            p("clip-trim.mp4"),
            "video",
            "mp4",
            Options {
                trim_start: 0.5,
                trim_end: 1.5,
                stream_copy: false,
                ..Default::default()
            },
            None,
        ),
        (
            p("clip.mp4"),
            p("clip-small.mp4"),
            "video",
            "mp4",
            Options {
                target_size_mb: 0.05,
                stream_copy: false,
                ..Default::default()
            },
            Some(probe.clone()),
        ),
    ];
    for (input, output, kind, target, opts, pr) in &cases {
        run(&ffmpeg_args_probe(
            input,
            output,
            kind,
            target,
            opts,
            pr.as_ref(),
        ));
        let size = fs::metadata(output).map(|m| m.len()).unwrap_or(0);
        assert!(size > 0, "{output} empty");
    }
    // Merge: concat the clip with itself (stream copy).
    let list = p("list.txt");
    fs::write(
        &list,
        format!(
            "{}\n{}\n",
            concat_list_line(&p("clip.mp4")),
            concat_list_line(&p("clip.mp4"))
        ),
    )
    .unwrap();
    run(&merge_args(
        &list,
        &p("merged.mp4"),
        "video",
        "mp4",
        &o,
        true,
    ));
    assert!(fs::metadata(p("merged.mp4")).unwrap().len() > 0);
}

#[test]
fn parallel_pool_actually_runs_n_at_once() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    for workers in [1usize, 4, 8] {
        let active = AtomicUsize::new(0);
        let max_active = AtomicUsize::new(0);
        let results = run_parallel(16, workers, |slot| {
            let now = active.fetch_add(1, Ordering::SeqCst) + 1;
            max_active.fetch_max(now, Ordering::SeqCst);
            std::thread::sleep(std::time::Duration::from_millis(60));
            active.fetch_sub(1, Ordering::SeqCst);
            slot * 2
        });
        assert_eq!(results, (0..16).map(|i| i * 2).collect::<Vec<_>>());
        assert_eq!(
            max_active.load(Ordering::SeqCst),
            workers,
            "workers={workers} must really run {workers} at once"
        );
    }
}
