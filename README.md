# OMA-Convert

Image / audio / video format converter for Linux (OneMoreApp),
 Rust + Tauri, conversion by ffmpeg.
Pastel caramel icon and theme by default, 10 themes, English default /
Korean saved.

## Build

```sh
./build-appimage.sh --install-deps --install
```

`--install-deps` also installs `ffmpeg` (the conversion engine).
If ffmpeg is missing at run time, the app shows the install command
(`sudo apt install ffmpeg` / `sudo pacman -S ffmpeg`) and disables
Convert instead of failing silently.
Test environment: Xubuntu 24.04 KDE X11 first, Arch next.

## How it works

- **Add files** with the button (kdialog/zenity picker), drag & drop
  onto the window, or "Open With" in the file manager. Adding files
  only builds a **preview list** (input → output, target format,
  size, status) — nothing converts automatically.
- **Formats**: image → PNG/JPG/WebP/BMP/AVIF/TIFF/GIF/ICO,
  audio → MP3/WAV/OGG/FLAC/M4A/Opus/AAC,
  video → MP4/WebM/MKV/MOV/AVI/GIF, plus audio extraction
  (video → MP3/M4A/WAV/FLAC/Opus/AAC/OGG). Video size:
  Original/1080p/720p/480p/360p (downscale only). Quality:
  High/Medium/Small file.
- **Parallel conversion** 1/2/4/8/16 at once, each file with its own
  progress graph, speed (×realtime), elapsed and remaining time,
  plus overall progress and per-file cancel.
- **Stream copy** (remux, near-instant and lossless) when the codecs
  already fit the target container; **GPU encoding** VAAPI/NVENC/
  Quick Sync is detected by a real test encode, Auto picks it, and a
  GPU failure retries once on CPU.
- **Trim** (start/end seconds), **merge** same-kind files into one
  (stream copy first, then re-encode), **per-file settings** (target
  format in the row, ⚙ for quality/size/trim/target size),
  **presets** (save/apply/delete), **target size MB** (bitrate from
  duration), **add folder** recursively with **folder structure
  keeping**, and **retry failed** only.
- **Output folder**: same folder as each source (default) or a folder
  you choose. **Nothing is overwritten**: if the output name already
  exists (or equals the input, or another planned output), it is
  numbered `name (2).ext`, `name (3).ext`, … and the preview shows
  it before you confirm. ffmpeg also runs with `-n` as a second guard.
- **Convert** asks preview + confirm first, then shows a progress
  window: overall percent + bar, current file percent (indeterminate
  bar when the duration is unknown — no fake %), finished/total
  count, and a Cancel button. Cancelling or failing removes the
  partial output so a half file is never mistaken for a result.
- **Done / failed** always ends with a summary notice (done / failed /
  skipped / cancelled counts, failure reasons, Open output folder).
  Unsupported or missing files stay in the list with their reason and
  are skipped, never silently dropped.
- Menus File/Edit/Tools/Help, program name in the title bar only,
  version in the bottom corner. Theme (10: Black, Dark Green, Navy,
  Dark Gray, Cafe Caramel, Light Gray, Slate Blue, Beige Pink,
  Lavender, Clean White), language, formats, quality and output
  folder are saved in `~/.local/share/omaconvert/settings.json`.
- Installing adds OMA-Convert to the file manager's "Open With" list
  for media files; it does not change your default media app.

## Notes

- Animated images (GIF) convert their first frame as an image;
  video → GIF makes an animated GIF. Transparency becomes black in
  JPG/BMP. Video subtitles are not carried over.
- No watermark, batch rename, or download features.

Version: omaconvert-v3 · v0.3.0

---

# OMA-Convert (한국어)

리눅스 이미지/오디오/동영상 형식 변환 프로그램 (OneMoreApp).
Format Factory 핵심만. Rust + Tauri, 변환은 ffmpeg 사용.
파스텔 카라멜 아이콘·테마 기본, 테마 10종, 영어 기본 / 한국어 저장.

## 빌드

```sh
./build-appimage.sh --install-deps --install
```

`--install-deps`에 `ffmpeg`(변환 엔진)도 포함됩니다. 실행할 때
ffmpeg가 없으면 설치 명령(`sudo apt install ffmpeg` /
`sudo pacman -S ffmpeg`)을 보여주고 변환 버튼을 끕니다.
테스트 환경: Xubuntu 24.04 KDE X11 먼저, 그다음 Arch.

## 사용법

- **파일 추가**: 버튼(kdialog/zenity), 창에 끌어다 놓기, 파일
  관리자 "다른 프로그램으로 열기". 추가하면 **미리보기 목록**
  (입력 → 출력, 형식, 크기, 상태)만 만들어지고 자동 변환은 없습니다.
- **형식**: 이미지 → PNG/JPG/WebP/BMP/AVIF/TIFF/GIF/ICO,
  오디오 → MP3/WAV/OGG/FLAC/M4A/Opus/AAC,
  동영상 → MP4/WebM/MKV/MOV/AVI/GIF + 오디오 추출
  (MP3/M4A/WAV/FLAC/Opus/AAC/OGG). 동영상 크기 원본/1080p/720p/480p/360p
  (줄이기만), 품질 높음/보통/작은 파일.
- **동시 변환** 1/2/4/8/16개, 파일마다 그래프·속도(배속)·걸린 시간·
  남은 시간, 전체 진행율, 파일별 취소.
- **스트림 복사**(재인코딩 없이 즉시, 무손실)와 **GPU 인코딩**
  VAAPI/NVENC/Quick Sync 실제 테스트 인코딩으로 감지, Auto 선택,
  GPU 실패 시 CPU로 한 번 재시도.
- **구간 자르기**, **하나로 합치기**(스트림 복사 먼저), **파일별
  설정**(행에서 형식, ⚙에서 품질/크기/자르기/목표 크기),
  **프리셋** 저장/적용/삭제, **목표 크기 MB**, **폴더 추가**와
  **폴더 구조 유지**, **실패한 것만 다시**.
- **출력 폴더**: 원본과 같은 폴더(기본) 또는 선택한 폴더.
  **덮어쓰기는 없습니다** — 이미 있는 이름이면 `이름 (2).확장자`처럼
  번호를 붙이고 미리보기에서 먼저 보여줍니다. ffmpeg `-n`도 함께 씁니다.
- **변환**은 미리보기 + 확인 후 시작하고, 진행 상태창에 전체
  진행율, 파일별 진행율(길이를 모르면 가짜 % 없이 움직이는 막대),
  끝난 개수, 취소 버튼이 나옵니다. 취소·실패하면 만들다 만
  출력 파일을 지워 반쪽 파일이 결과로 남지 않습니다.
- **완료/실패**는 항상 요약 알림(완료/실패/건너뜀/취소 개수,
  실패 이유, 출력 폴더 열기)으로 끝납니다. 지원하지 않는 파일은
  이유와 함께 목록에 남고 건너뜁니다.
- 메뉴 파일/편집/도구/도움말, 프로그램 이름은 타이틀바에만,
  버전은 하단 구석에. 테마 10종, 언어, 형식, 품질, 출력 폴더는
  `~/.local/share/omaconvert/settings.json`에 저장됩니다.
- 설치하면 미디어 파일 "다른 프로그램으로 열기"에 나오고,
  기본 미디어 앱은 바꾸지 않습니다.

## 참고

- 움직이는 이미지는 이미지로 변환하면 첫 장면만, 동영상→GIF는
  움직이는 GIF가 됩니다. 투명 배경은 JPG/BMP에서 검정이 되고,
  동영상 자막은 옮기지 않습니다.
- 워터마크, 일괄 이름변경, 다운로드는 없습니다.

버전: omaconvert-v3 · v0.3.0

---

## 변경기록 (Changelog)

### v3 · v0.3.0 (2026-12-27)
- 동시 변환 1/2/4/8/16 + 파일별 그래프·속도·시간, 파일별 취소.
- 스트림 복사(remux), GPU 감지(VAAPI/NVENC/QSV 실제 테스트 인코딩,
  실패 시 CPU 재시도).
- 형식 추가 AVIF/TIFF/GIF/ICO/Opus/AAC/MOV/AVI + 오디오 추출.
- 구간 자르기, 하나로 합치기, 파일별 설정, 프리셋, 목표 크기,
  폴더 추가·구조 유지, 실패한 것만 다시.
- 코어 테스트 16개(실제 ffmpeg 변환·동시 실행 포함). Tauri 전체
  빌드는 gdk 없는 환경이라 사용자 PC 확인이 남아 있음.

### v2 · v0.2.0 (2026-12-24)
- 표시 이름 OMA-Convert로 통일. 기능 변경 없음.

### v1 · v0.2.0 (2026-12-23)
- 첫 버전: 이미지(PNG/JPG/WebP/BMP)·오디오(MP3/WAV/OGG/FLAC/M4A)·
  동영상(MP4/WebM/MKV, 크기/품질 선택) 변환 핵심만.
- 파일 추가(버튼/드래그앤드롭/Open With) → 미리보기(입력→출력,
  번호 붙임 표시) → 확인 후 변환. 자동 실행 없음.
- 덮어쓰기 금지: 같은 이름은 `이름 (2).확장자`로 번호 붙임 + ffmpeg `-n`.
- 진행 상태창: 전체/파일별 진행율, 개수, 취소. 완료·실패 요약 알림,
  실패 이유 표시, 부분 출력 정리.
- ffmpeg 없으면 설치 안내 표시 + 변환 버튼 비활성.
  `--install-deps`에 ffmpeg 포함.
- 파스텔 카라멜 아이콘(변환 화살표, 동물 얼굴 요소 없음)·기본 테마,
  테마 10종, 영어 기본/한국어 저장, 하단 버전 표시, studio json 포함.
