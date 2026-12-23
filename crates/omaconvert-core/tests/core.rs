use omaconvert_core::*;
use std::fs;
use std::path::PathBuf;

fn tmpdir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "omaconvert-test-{}-{}",
        std::process::id(),
        tag
    ));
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
        image_format: "tiff".into(),
        audio_format: "MP3".into(),
        video_format: "avi".into(),
        video_height: 999,
        quality: "ultra".into(),
    }
    .normalized();
    assert_eq!(o.image_format, "jpg");
    assert_eq!(o.audio_format, "mp3");
    assert_eq!(o.video_format, "mp4");
    assert_eq!(o.video_height, 0);
    assert_eq!(o.quality, "medium");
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
    assert!(items[0].output.ends_with("photo (2).jpg"), "{}", items[0].output);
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
    let items = plan(
        &[a, b],
        &out.display().to_string(),
        &Options::default(),
    );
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
        &Options { video_height: 720, quality: "small".into(), ..Default::default() },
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
