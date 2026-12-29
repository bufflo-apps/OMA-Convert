"use strict";
/* OMA-Convert v3 frontend.
   Adding files/folders only builds a preview plan (input -> output,
   numbered instead of overwriting, folder structure kept).
   Conversion starts only from the Convert button, after preview +
   confirm. Conversions run in parallel (1/2/4/8/16), each file with
   its own graph, speed, elapsed and remaining time. Stream copy,
   GPU detection, trim, merge, per-file settings, presets, target
   size and failed-only retry are all on screen. */

const THEMES = ["black", "dark-green", "navy", "dark-gray", "caramel",
  "light-gray", "slate", "beige-pink", "lavender", "clean-white"];
const THEME_LABELS = {
  black: "Black", "dark-green": "Dark Green", navy: "Navy",
  "dark-gray": "Dark Gray", caramel: "Cafe Caramel",
  "light-gray": "Light Gray", slate: "Slate Blue",
  "beige-pink": "Beige Pink", lavender: "Lavender",
  "clean-white": "Clean White",
};
const IMAGE_INPUTS = ["png", "jpg", "jpeg", "webp", "bmp", "gif", "tif", "tiff", "avif", "heic", "ico", "jxl"];
const AUDIO_INPUTS = ["mp3", "wav", "ogg", "oga", "flac", "m4a", "aac", "opus", "wma", "aiff", "aif", "amr", "alac"];
const VIDEO_INPUTS = ["mp4", "webm", "mkv", "mov", "avi", "m4v", "mpg", "mpeg", "wmv", "flv", "ts", "m2ts", "3gp", "ogv", "vob"];
const TARGETS = {
  image: ["png", "jpg", "webp", "bmp", "avif", "tiff", "gif", "ico"],
  audio: ["mp3", "wav", "ogg", "flac", "m4a", "opus", "aac"],
  video: ["mp4", "webm", "mkv", "mov", "avi", "gif",
    "mp3", "m4a", "wav", "flac", "opus", "aac", "ogg"],
};

/* ---------- pure helpers (node-tested) ---------- */
function escapeHtml(s) {
  return String(s ?? "").replace(/&/g, "&amp;").replace(/</g, "&lt;")
    .replace(/>/g, "&gt;").replace(/"/g, "&quot;");
}
function baseName(path) {
  return String(path || "").replace(/\/+$/, "").split("/").pop() || "";
}
function dirName(path) {
  const p = String(path || "").replace(/\/+$/, "");
  const i = p.lastIndexOf("/");
  return i <= 0 ? "/" : p.slice(0, i);
}
function extOf(path) {
  const name = baseName(path);
  const i = name.lastIndexOf(".");
  return i > 0 ? name.slice(i + 1).toLowerCase() : "";
}
function kindOf(path) {
  const e = extOf(path);
  if (IMAGE_INPUTS.includes(e)) return "image";
  if (AUDIO_INPUTS.includes(e)) return "audio";
  if (VIDEO_INPUTS.includes(e)) return "video";
  return "";
}
function kindIcon(kind) {
  return kind === "image" ? "🖼" : kind === "audio" ? "🎵"
    : kind === "video" ? "🎬" : "❔";
}
function fmtBytes(n) {
  n = Number(n) || 0;
  if (!n) return "0 B";
  const u = ["B", "KB", "MB", "GB", "TB"]; let i = 0;
  while (n >= 1024 && i < u.length - 1) { n /= 1024; i++; }
  return `${n >= 100 ? Math.round(n) : n.toFixed(1)} ${u[i]}`;
}
function fmtTime(sec) {
  if (sec == null || sec < 0 || !isFinite(sec)) return "--:--";
  sec = Math.round(sec);
  const h = Math.floor(sec / 3600), m = Math.floor((sec % 3600) / 60), s = sec % 60;
  const mm = h ? String(m).padStart(2, "0") : String(m);
  return `${h ? h + ":" : ""}${mm}:${String(s).padStart(2, "0")}`;
}
function dedupePaths(existing, added) {
  const seen = new Set(existing);
  const out = [...existing];
  for (const p of added || []) {
    if (p && !seen.has(p)) { seen.add(p); out.push(p); }
  }
  return out;
}
function overallPercent(doneCount, total, currentPercent) {
  if (!total) return 0;
  const cur = currentPercent == null ? 0
    : Math.min(100, Math.max(0, currentPercent)) / 100;
  return Math.min(100, Math.round(((doneCount + cur) / total) * 1000) / 10);
}
function summarize(results) {
  const s = { done: 0, failed: 0, skipped: 0, cancelled: 0 };
  for (const r of results || []) {
    if (s[r.status] != null) s[r.status]++;
  }
  return s;
}
function simpleJob(path) {
  return { path, rel_dir: "", target: "", quality: "",
    video_height: null, trim_start: null, trim_end: null, target_size_mb: null };
}

const STR = {
  en: {
    menuFile: "File", menuEdit: "Edit", menuTools: "Tools", menuHelp: "Help",
    theme: "Theme", addFiles: "＋ Add files", addFolder: "＋ Add folder",
    clearList: "Clear list", mergeBtn: "Merge into one", retryBtn: "Retry failed",
    dropHint: "or drop image / audio / video files onto this window",
    optImage: "🖼 Image →", optAudio: "🎵 Audio →", optVideo: "🎬 Video →",
    optHeight: "Video size", heightOrig: "Original", optQuality: "Quality",
    qHigh: "High", qMedium: "Medium", qSmall: "Small file",
    optConcurrency: "Parallel", optStreamCopy: "Stream copy when possible (fast)",
    optGpu: "GPU", optTrim: "Trim (sec)", optTargetSize: "Target size MB",
    optPreset: "Preset", presetSave: "Save", presetDel: "Delete",
    gpuNone: "(none detected — CPU)", gpuFound: (l) => `(detected: ${l})`,
    sameFolder: "Save in the same folder as each source",
    keepStructure: "Keep folder structure",
    outDirPh: "Output folder", pickFolder: "Choose folder…",
    openFolder: "Open output folder",
    colInput: "Input", colOutput: "Output (preview)", colSize: "Size",
    colStatus: "Status",
    emptyNote: "No files yet. Add files or a folder, or drop them here — nothing converts until you press Convert.",
    cancel: "Cancel", closeBtn: "Close", convert: "Convert",
    count: (n, ready) => `${n} file(s) · ${ready} ready`,
    stReady: "Ready", stRenamed: "Ready · numbered (no overwrite)",
    stUnsupported: "Unsupported type", stMissing: "File not found",
    stConverting: "Converting…", stDone: "Done ✓", stFailed: "Failed",
    stSkipped: "Skipped", stCancelled: "Cancelled",
    noFiles: "Add at least one file first.",
    noneReady: "Nothing can be converted in this list.",
    ffmpegMissing: (hint) => `ffmpeg is not installed, so converting cannot run. Install it, then reopen the app: <code>${hint}</code> (or build with ./build-appimage.sh --install-deps --install)`,
    confirmTitle: "Convert these files?",
    confirmBody: (list, skipped) =>
      `<p>Nothing is overwritten — a name that already exists gets a number like “ (2)”.</p><ul>${list}</ul>${skipped}`,
    confirmSkipped: (n) => `<p class="bad">${n} file(s) cannot be converted and will be skipped.</p>`,
    convertBtn: "Convert", cancelBtn: "Cancel",
    convertingTitle: (active, total) => `Converting — ${active} running / ${total} file(s)`,
    overallStats: (done, total, active) => `Finished ${done} / ${total} · ${active} running`,
    doneTitle: "Done ✓", failedTitle: "Finished with failures",
    summary: (s) => `Done ${s.done} · Failed ${s.failed} · Skipped ${s.skipped} · Cancelled ${s.cancelled}`,
    failedList: (list) => `<p class="bad">Failed / skipped:</p><ul>${list}</ul>`,
    openOut: "Open output folder",
    cleared: "List cleared.", added: (n) => `${n} file(s) added — check the preview, then press Convert.`,
    removeTitle: "Remove from list", perFileTitle: "Per-file settings",
    quit: "Quit", aboutMenu: "About", shortcutsMenu: "Shortcuts",
    themeMenu: "Theme", language: "한국어",
    about: "OMA-Convert v3 — image / audio / video converter.\nImage PNG/JPG/WebP/BMP/AVIF/TIFF/GIF/ICO · Audio MP3/WAV/OGG/FLAC/M4A/Opus/AAC · Video MP4/WebM/MKV/MOV/AVI/GIF + audio extraction.\nParallel conversion, stream copy, GPU (VAAPI/NVENC/QSV) with CPU fallback, trim, merge, per-file settings, presets, target size, folder structure. Uses ffmpeg; nothing converts automatically and outputs are numbered instead of overwriting.",
    shortcuts: "Ctrl+O add files · Ctrl+Enter convert",
    pickFailed: (e) => `File picker failed: ${e}`,
    convertFailed: (e) => `Conversion could not start: ${e}`,
    mergeNeed: "Merge needs at least 2 files of the same kind (audio or video).",
    mergeTitle: "Merge into one file?",
    mergeBody: (n, list) => `<p>${n} file(s) will be merged in list order. Stream copy is tried first, then re-encode. Nothing is overwritten.</p><ul>${list}</ul>`,
    mergeBtn2: "Merge",
    presetNameTitle: "Save preset", presetNamePh: "Preset name",
    presetSaved: (n) => `Preset “${n}” saved.`,
    presetNone: "(no preset)",
    perFile: "Per-file settings", pfTarget: "Target format", pfQuality: "Quality",
    pfHeight: "Video size", pfTrimStart: "Trim start (sec)", pfTrimEnd: "Trim end (sec)",
    pfTargetSize: "Target size MB", pfInherit: "(inherit)", pfSave: "Apply",
    speedEta: (pct, speed, elapsed, eta) =>
      `${pct == null ? "…" : Math.round(pct) + "%"}${speed ? ` · ${speed.toFixed(1)}x` : ""} · ${fmtTime(elapsed)} / -${fmtTime(eta)}`,
  },
  ko: {
    menuFile: "파일", menuEdit: "편집", menuTools: "도구", menuHelp: "도움말",
    theme: "테마", addFiles: "＋ 파일 추가", addFolder: "＋ 폴더 추가",
    clearList: "목록 비우기", mergeBtn: "하나로 합치기", retryBtn: "실패한 것만 다시",
    dropHint: "또는 이미지/오디오/동영상 파일을 이 창에 끌어다 놓으세요",
    optImage: "🖼 이미지 →", optAudio: "🎵 오디오 →", optVideo: "🎬 동영상 →",
    optHeight: "동영상 크기", heightOrig: "원본", optQuality: "품질",
    qHigh: "높음", qMedium: "보통", qSmall: "작은 파일",
    optConcurrency: "동시 변환", optStreamCopy: "가능하면 스트림 복사 (빠름)",
    optGpu: "GPU", optTrim: "구간 자르기 (초)", optTargetSize: "목표 크기 MB",
    optPreset: "프리셋", presetSave: "저장", presetDel: "삭제",
    gpuNone: "(감지 안 됨 — CPU)", gpuFound: (l) => `(감지: ${l})`,
    sameFolder: "원본과 같은 폴더에 저장",
    keepStructure: "폴더 구조 유지",
    outDirPh: "출력 폴더", pickFolder: "폴더 선택…",
    openFolder: "출력 폴더 열기",
    colInput: "입력", colOutput: "출력 (미리보기)", colSize: "크기",
    colStatus: "상태",
    emptyNote: "아직 파일이 없어요. 파일이나 폴더를 추가하거나 끌어다 놓으세요 — 변환을 누르기 전에는 아무것도 변환되지 않아요.",
    cancel: "취소", closeBtn: "닫기", convert: "변환",
    count: (n, ready) => `${n}개 · 변환 가능 ${ready}개`,
    stReady: "준비됨", stRenamed: "준비됨 · 번호 붙임 (덮어쓰기 없음)",
    stUnsupported: "지원하지 않는 형식", stMissing: "파일 없음",
    stConverting: "변환 중…", stDone: "완료 ✓", stFailed: "실패",
    stSkipped: "건너뜀", stCancelled: "취소됨",
    noFiles: "먼저 파일을 추가하세요.",
    noneReady: "이 목록에서 변환할 수 있는 파일이 없어요.",
    ffmpegMissing: (hint) => `ffmpeg가 없어서 변환을 실행할 수 없어요. 설치한 뒤 앱을 다시 여세요: <code>${hint}</code> (또는 ./build-appimage.sh --install-deps --install 로 빌드)`,
    confirmTitle: "이 파일들을 변환할까요?",
    confirmBody: (list, skipped) =>
      `<p>아무것도 덮어쓰지 않아요 — 이미 있는 이름은 “ (2)”처럼 번호를 붙여요.</p><ul>${list}</ul>${skipped}`,
    confirmSkipped: (n) => `<p class="bad">${n}개는 변환할 수 없어서 건너뜁니다.</p>`,
    convertBtn: "변환", cancelBtn: "취소",
    convertingTitle: (active, total) => `변환 중 — ${active}개 실행 / 전체 ${total}개`,
    overallStats: (done, total, active) => `끝난 파일 ${done} / ${total} · 실행 중 ${active}개`,
    doneTitle: "완료 ✓", failedTitle: "실패가 있어요",
    summary: (s) => `완료 ${s.done} · 실패 ${s.failed} · 건너뜀 ${s.skipped} · 취소 ${s.cancelled}`,
    failedList: (list) => `<p class="bad">실패/건너뜀:</p><ul>${list}</ul>`,
    openOut: "출력 폴더 열기",
    cleared: "목록을 비웠어요.", added: (n) => `${n}개 추가했어요 — 미리보기를 확인하고 변환을 누르세요.`,
    removeTitle: "목록에서 빼기", perFileTitle: "파일별 설정",
    quit: "종료", aboutMenu: "정보", shortcutsMenu: "단축키",
    themeMenu: "테마", language: "English",
    about: "OMA-Convert v3 — 이미지/오디오/동영상 변환.\n이미지 PNG/JPG/WebP/BMP/AVIF/TIFF/GIF/ICO · 오디오 MP3/WAV/OGG/FLAC/M4A/Opus/AAC · 동영상 MP4/WebM/MKV/MOV/AVI/GIF + 오디오 추출.\n동시 변환, 스트림 복사, GPU(VAAPI/NVENC/QSV, 실패 시 CPU), 구간 자르기, 합치기, 파일별 설정, 프리셋, 목표 크기, 폴더 구조 유지. ffmpeg 사용, 자동 변환 없음, 덮어쓰는 대신 번호 붙임.",
    shortcuts: "Ctrl+O 파일 추가 · Ctrl+Enter 변환",
    pickFailed: (e) => `파일 선택 실패: ${e}`,
    convertFailed: (e) => `변환을 시작하지 못했어요: ${e}`,
    mergeNeed: "합치기는 같은 종류(오디오 또는 동영상) 파일이 2개 이상 필요해요.",
    mergeTitle: "하나로 합칠까요?",
    mergeBody: (n, list) => `<p>${n}개를 목록 순서대로 합쳐요. 스트림 복사를 먼저 시도하고, 안 되면 다시 인코딩해요. 덮어쓰지 않아요.</p><ul>${list}</ul>`,
    mergeBtn2: "합치기",
    presetNameTitle: "프리셋 저장", presetNamePh: "프리셋 이름",
    presetSaved: (n) => `프리셋 “${n}” 저장했어요.`,
    presetNone: "(프리셋 없음)",
    perFile: "파일별 설정", pfTarget: "목표 형식", pfQuality: "품질",
    pfHeight: "동영상 크기", pfTrimStart: "자르기 시작 (초)", pfTrimEnd: "자르기 끝 (초)",
    pfTargetSize: "목표 크기 MB", pfInherit: "(전체 설정 따름)", pfSave: "적용",
    speedEta: (pct, speed, elapsed, eta) =>
      `${pct == null ? "…" : Math.round(pct) + "%"}${speed ? ` · ${speed.toFixed(1)}x` : ""} · ${fmtTime(elapsed)} / -${fmtTime(eta)}`,
  },
};

if (typeof module !== "undefined" && module.exports) {
  module.exports = { THEMES, TARGETS, escapeHtml, baseName, dirName, extOf,
    kindOf, fmtBytes, fmtTime, dedupePaths, overallPercent, summarize, simpleJob };
}

/* ---------- app (browser only) ---------- */
if (typeof document !== "undefined") {
  const $ = (id) => document.getElementById(id);
  const hasTauri = !!window.__TAURI__?.core?.invoke;
  const invoke = (cmd, args) => window.__TAURI__.core.invoke(cmd, args || {});
  let settings = { theme: "caramel", lang: "en", imageFormat: "jpg",
    audioFormat: "mp3", videoFormat: "mp4", videoHeight: 0,
    quality: "medium", sameFolder: true, outDir: "",
    concurrency: 4, streamCopy: true, gpu: "auto",
    trimStart: 0, trimEnd: 0, targetSizeMb: 0, keepStructure: true,
    presets: {}, presetName: "" };
  let jobs = [];         // JobInput objects, in order
  let planItems = [];    // preview from the backend, same order
  let rowState = {};     // index -> {status, percent, reason, speed, elapsed, eta, outBytes}
  let probeMap = {};     // path -> ProbeInfo
  let converting = false;
  let ffmpegOk = true;
  let activeIndexMap = null; // backend index -> row index (retry subsets)
  let mergeMode = false;

  const t = (k, ...a) => {
    const v = (STR[settings.lang] || STR.en)[k] ?? STR.en[k] ?? k;
    return typeof v === "function" ? v(...a) : v;
  };
  let toastTimer = null;
  function toast(msg) {
    const el = $("toast");
    el.textContent = msg; el.classList.remove("hidden");
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => el.classList.add("hidden"), 3200);
  }
  function saveSettings() {
    if (hasTauri) invoke("save_settings", { settings }).catch(() => {});
  }
  function modal(title, bodyHtml, buttons) {
    return new Promise((resolve) => {
      $("modal-title").textContent = title;
      $("modal-body").innerHTML = bodyHtml;
      const btns = $("modal-btns"); btns.innerHTML = "";
      const done = (v) => { $("modal").classList.add("hidden"); resolve(v); };
      for (const b of buttons) {
        const btn = document.createElement("button");
        btn.textContent = b.label;
        if (b.primary) btn.className = "primary";
        if (b.danger) btn.className = "danger";
        btn.onclick = () => done(b.value);
        btns.appendChild(btn);
      }
      $("modal").classList.remove("hidden");
      $("modal").onclick = (e) => { if (e.target === $("modal")) done(null); };
    });
  }

  function options() {
    return {
      image_format: settings.imageFormat,
      audio_format: settings.audioFormat,
      video_format: settings.videoFormat,
      video_height: Number(settings.videoHeight) || 0,
      quality: settings.quality,
      concurrency: Number(settings.concurrency) || 4,
      stream_copy: !!settings.streamCopy,
      gpu: settings.gpu || "auto",
      trim_start: Number(settings.trimStart) || 0,
      trim_end: Number(settings.trimEnd) || 0,
      target_size_mb: Number(settings.targetSizeMb) || 0,
      keep_structure: !!settings.keepStructure,
    };
  }
  function outDir() {
    return settings.sameFolder ? "" : ($("out-dir").value.trim() || settings.outDir || "");
  }

  function localPlan() {
    const target = { image: settings.imageFormat, audio: settings.audioFormat,
      video: settings.videoFormat };
    return jobs.map((job) => {
      const kind = kindOf(job.path);
      if (!kind) return { input: job.path, output: "", kind: "", target: "",
        size: 0, status: "unsupported", renamed: false, reason: "", rel_dir: job.rel_dir || "" };
      const tgt = (job.target && TARGETS[kind].includes(job.target))
        ? job.target : target[kind];
      const stem = baseName(job.path).replace(/\.[^.]*$/, "");
      let dir = settings.sameFolder ? dirName(job.path) : (outDir() || dirName(job.path));
      if (!settings.sameFolder && settings.keepStructure && job.rel_dir) {
        dir = `${dir}/${job.rel_dir}`;
      }
      return { input: job.path, output: `${dir}/${stem}.${tgt}`, kind,
        target: tgt, size: 0, status: "ready", renamed: false, reason: "",
        rel_dir: job.rel_dir || "" };
    });
  }

  async function refreshPlan() {
    if (hasTauri && jobs.length) {
      try {
        planItems = await invoke("plan_convert",
          { inputs: jobs, outDir: outDir(), options: options() });
      } catch (e) { planItems = localPlan(); }
    } else {
      planItems = localPlan();
    }
    renderList();
  }

  function infoLine(item) {
    const p = probeMap[item.input];
    if (!p) return dirName(item.input);
    const parts = [];
    if (p.duration_us) parts.push(fmtTime(p.duration_us / 1e6));
    if (p.width && p.height) parts.push(`${p.width}×${p.height}`);
    if (p.video_codec) parts.push(p.video_codec);
    if (p.audio_codec) parts.push(p.audio_codec);
    return parts.length ? `${parts.join(" · ")} — ${dirName(item.input)}`
      : dirName(item.input);
  }

  function statusText(item, idx) {
    const rs = rowState[idx];
    if (rs) {
      if (rs.status === "converting") {
        return `${t("stConverting")} ${t("speedEta", rs.percent, rs.speed, rs.elapsed, rs.eta)}`;
      }
      if (rs.status === "done") return t("stDone") + (rs.reason ? ` · ${rs.reason}` : "");
      if (rs.status === "failed") return `${t("stFailed")}: ${rs.reason || ""}`;
      if (rs.status === "skipped") return `${t("stSkipped")}: ${rs.reason || ""}`;
      if (rs.status === "cancelled") return t("stCancelled");
    }
    if (item.status === "ready") return item.renamed ? t("stRenamed") : t("stReady");
    if (item.status === "unsupported") return t("stUnsupported");
    if (item.status === "missing") return t("stMissing");
    return item.status;
  }
  function statusClass(item, idx) {
    const rs = rowState[idx];
    if (rs) return rs.status;
    return item.status === "ready" && item.renamed ? "renamed" : item.status;
  }

  function renderList() {
    const list = $("file-list");
    list.innerHTML = "";
    $("empty-note").classList.toggle("hidden", jobs.length > 0);
    const ready = planItems.filter((i) => i.status === "ready").length;
    $("count-label").textContent = jobs.length ? t("count", jobs.length, ready) : "";
    $("convert-btn").disabled = converting || !ready || !ffmpegOk;
    $("merge-btn").disabled = converting || ready < 2 || !ffmpegOk;
    const failedCount = Object.values(rowState)
      .filter((r) => r.status === "failed" || r.status === "cancelled").length;
    $("retry-btn").classList.toggle("hidden", converting || !failedCount);
    planItems.forEach((item, idx) => {
      const row = document.createElement("div");
      row.className = "file-row";
      const rs = rowState[idx];
      const mini = rs?.status === "converting"
        ? `<div class="mini-bar"><div class="mini-fill${rs.percent == null ? " indeterminate" : ""}" style="width:${rs.percent ?? 0}%"></div></div>`
        : "";
      const targetSel = item.kind
        ? `<select class="target-sel" title="${escapeHtml(t("pfTarget"))}" ${converting ? "disabled" : ""}>` +
          TARGETS[item.kind].map((f) =>
            `<option value="${f}" ${f === item.target ? "selected" : ""}>${f.toUpperCase()}</option>`).join("") +
          `</select>`
        : "";
      row.innerHTML =
        `<span class="kind">${kindIcon(item.kind)}</span>` +
        `<span><div class="name" title="${escapeHtml(item.input)}">${escapeHtml(baseName(item.input))}</div>` +
        `<div class="info" title="${escapeHtml(item.input)}">${escapeHtml(infoLine(item))}</div></span>` +
        `<span class="arrow">→</span>` +
        (item.output
          ? `<span><div class="name" title="${escapeHtml(item.output)}">${escapeHtml(baseName(item.output))}${targetSel}</div>` +
            `<div class="dir">${escapeHtml(dirName(item.output))}</div></span>`
          : `<span class="muted">—</span>`) +
        `<span class="size">${item.size ? fmtBytes(item.size) : ""}</span>` +
        `<span class="status ${statusClass(item, idx)}" title="${escapeHtml(statusText(item, idx))}">${escapeHtml(statusText(item, idx))}${mini}</span>` +
        `<span class="row-btns"><button class="remove-btn gear-btn" title="${escapeHtml(t("perFileTitle"))}" ${converting ? "disabled" : ""}>⚙</button>` +
        `<button class="remove-btn" title="${escapeHtml(t("removeTitle"))}" ${converting ? "disabled" : ""}>✕</button></span>`;
      const sel = row.querySelector(".target-sel");
      if (sel) sel.onchange = () => { jobs[idx].target = sel.value; refreshPlan(); };
      row.querySelector(".gear-btn").onclick = () => perFileSettings(idx);
      row.querySelectorAll(".remove-btn")[1].onclick = () => {
        jobs.splice(idx, 1);
        const next = {};
        Object.entries(rowState).forEach(([k, v]) => {
          const n = Number(k);
          if (n < idx) next[n] = v;
          else if (n > idx) next[n - 1] = v;
        });
        rowState = next;
        refreshPlan();
      };
      list.appendChild(row);
    });
    renderProgressRows();
  }

  function renderProgressRows() {
    const wrap = $("progress-rows");
    if (!wrap) return;
    const active = Object.entries(rowState)
      .filter(([, r]) => r.status === "converting")
      .sort((a, b) => Number(a[0]) - Number(b[0]));
    wrap.innerHTML = "";
    for (const [idxStr, rs] of active) {
      const idx = Number(idxStr);
      const item = planItems[idx];
      const name = item ? baseName(item.input) : rs.name || "";
      const div = document.createElement("div");
      div.className = "prow";
      div.innerHTML =
        `<span class="pname" title="${escapeHtml(name)}">${escapeHtml(name)}</span>` +
        `<span class="pbar"><span class="pfill${rs.percent == null ? " indeterminate" : ""}" style="display:block;width:${rs.percent ?? 0}%"></span></span>` +
        `<span class="pstats">${escapeHtml(t("speedEta", rs.percent, rs.speed, rs.elapsed, rs.eta))}${rs.outBytes ? ` · ${fmtBytes(rs.outBytes)}` : ""}</span>` +
        `<button title="${escapeHtml(t("cancel"))}">✕</button>`;
      div.querySelector("button").onclick = () => {
        if (!hasTauri) return;
        const backendIdx = activeIndexMap
          ? activeIndexMap.indexOf(idx) : idx;
        if (backendIdx >= 0) invoke("cancel_one", { index: backendIdx }).catch(() => {});
      };
      wrap.appendChild(div);
    }
  }

  async function probeNew(paths) {
    if (!hasTauri || !paths.length) return;
    try {
      const infos = await invoke("probe_files", { paths });
      paths.forEach((p, i) => { if (infos[i]) probeMap[p] = infos[i]; });
      renderList();
    } catch (e) { /* probe is display + stream-copy help only */ }
  }

  async function addJobs(newJobs) {
    const key = (j) => `${j.path}\n${j.rel_dir || ""}`;
    const seen = new Set(jobs.map(key));
    let added = 0;
    const newPaths = [];
    for (const j of newJobs || []) {
      if (j?.path && !seen.has(key(j))) {
        seen.add(key(j));
        jobs.push({ ...simpleJob(j.path), ...j });
        added++;
        if (!probeMap[j.path]) newPaths.push(j.path);
      }
    }
    if (added) toast(t("added", added));
    await refreshPlan();
    probeNew(newPaths);
  }
  async function addFiles(paths) {
    await addJobs((paths || []).map((p) => simpleJob(p)));
  }

  async function pickAndAdd() {
    if (!hasTauri) return;
    try {
      const picked = await invoke("pick_files", { current: settings.outDir || "" });
      if (picked?.length) await addFiles(picked);
    } catch (e) { toast(t("pickFailed", e)); }
  }
  async function pickFolderAndAdd() {
    if (!hasTauri) return;
    try {
      const picked = await invoke("pick_folder", { current: settings.outDir || "" });
      if (!picked) return;
      const found = await invoke("scan_folder", { path: picked });
      if (found?.length) await addJobs(found);
      else toast(t("noneReady"));
    } catch (e) { toast(t("pickFailed", e)); }
  }

  async function perFileSettings(idx) {
    const job = jobs[idx];
    const item = planItems[idx];
    if (!job || !item?.kind) return;
    const num = (v) => (v == null ? "" : v);
    const body =
      `<div class="modal-form">` +
      `<label>${escapeHtml(t("pfTarget"))}</label><select id="pf-target">` +
      `<option value="">${escapeHtml(t("pfInherit"))}</option>` +
      TARGETS[item.kind].map((f) =>
        `<option value="${f}" ${job.target === f ? "selected" : ""}>${f.toUpperCase()}</option>`).join("") +
      `</select>` +
      `<label>${escapeHtml(t("pfQuality"))}</label><select id="pf-quality">` +
      `<option value="">${escapeHtml(t("pfInherit"))}</option>` +
      ["high", "medium", "small"].map((q) =>
        `<option value="${q}" ${job.quality === q ? "selected" : ""}>${escapeHtml(t(q === "high" ? "qHigh" : q === "small" ? "qSmall" : "qMedium"))}</option>`).join("") +
      `</select>` +
      `<label>${escapeHtml(t("pfHeight"))}</label><select id="pf-height">` +
      `<option value="">${escapeHtml(t("pfInherit"))}</option>` +
      [0, 1080, 720, 480, 360].map((h) =>
        `<option value="${h}" ${job.video_height === h ? "selected" : ""}>${h === 0 ? escapeHtml(t("heightOrig")) : h + "p"}</option>`).join("") +
      `</select>` +
      `<label>${escapeHtml(t("pfTrimStart"))}</label><input id="pf-ts" type="number" min="0" step="0.1" value="${num(job.trim_start)}">` +
      `<label>${escapeHtml(t("pfTrimEnd"))}</label><input id="pf-te" type="number" min="0" step="0.1" value="${num(job.trim_end)}">` +
      `<label>${escapeHtml(t("pfTargetSize"))}</label><input id="pf-size" type="number" min="0" step="0.1" value="${num(job.target_size_mb)}">` +
      `</div>`;
    perFileSettings._values = { target: job.target || "", quality: job.quality || "",
      height: job.video_height == null ? "" : String(job.video_height),
      ts: job.trim_start == null ? "" : String(job.trim_start),
      te: job.trim_end == null ? "" : String(job.trim_end),
      size: job.target_size_mb == null ? "" : String(job.target_size_mb) };
    const promise = modal(`${t("perFile")} — ${baseName(job.path)}`, body,
      [{ label: t("cancelBtn"), value: null },
       { label: t("pfSave"), value: true, primary: true }]);
    const ok = await promise;
    if (ok !== true) return;
    // Modal is closed by now; read values before it hid is impossible,
    // so values were captured on input via the change listener below.
    const v = perFileSettings._values || {};
    job.target = v.target || "";
    job.quality = v.quality || "";
    job.video_height = v.height === "" || v.height == null ? null : Number(v.height);
    job.trim_start = v.ts === "" || v.ts == null ? null : Number(v.ts);
    job.trim_end = v.te === "" || v.te == null ? null : Number(v.te);
    job.target_size_mb = v.size === "" || v.size == null ? null : Number(v.size);
    refreshPlan();
  }
  // Capture per-file modal values live (modal closes before resolve).
  document.addEventListener("input", (e) => {
    const ids = { "pf-target": "target", "pf-quality": "quality",
      "pf-height": "height", "pf-ts": "ts", "pf-te": "te", "pf-size": "size" };
    if (ids[e.target.id]) {
      perFileSettings._values = perFileSettings._values || {};
      perFileSettings._values[ids[e.target.id]] = e.target.value;
    }
    if (e.target.id === "preset-name") presetSave._name = e.target.value;
  });
  document.addEventListener("change", (e) => {
    const ids = { "pf-target": "target", "pf-quality": "quality", "pf-height": "height" };
    if (ids[e.target.id]) {
      perFileSettings._values = perFileSettings._values || {};
      perFileSettings._values[ids[e.target.id]] = e.target.value;
    }
  });

  let lastProgressRender = 0;
  function setProgress(p) {
    $("progress-wrap").classList.remove("hidden");
    $("progress-close").classList.add("hidden");
    $("cancel-btn").classList.remove("hidden");
    const overall = Math.round((p.overall_percent ?? 0) * 10) / 10;
    $("progress-fill").style.width = `${overall}%`;
    $("progress-percent").textContent = `${overall}%`;
    const rowIdx = mergeMode ? -1
      : (activeIndexMap ? activeIndexMap[p.index] : p.index);
    if (p.phase === "start" || p.phase === "progress") {
      if (rowIdx >= 0) {
        rowState[rowIdx] = { status: "converting", percent: p.percent,
          speed: p.speed || 0, elapsed: p.elapsed_sec || 0,
          eta: p.eta_sec ?? -1, outBytes: p.out_bytes || 0,
          name: baseName(p.input || "") };
      }
      $("progress-title").textContent =
        t("convertingTitle", p.active || 1, p.total);
      const fill = $("progress-file-fill");
      fill.classList.toggle("indeterminate", p.percent == null);
      fill.style.width = p.percent == null ? "" : `${p.percent}%`;
      $("progress-file-text").textContent = p.input
        ? `${baseName(p.input)} · ${t("speedEta", p.percent, p.speed, p.elapsed_sec, p.eta_sec)}`
        : "";
    } else if (p.phase === "file-done" || p.phase === "file-failed") {
      if (rowIdx >= 0) {
        rowState[rowIdx] = p.phase === "file-done"
          ? { status: "done", percent: 100, reason: p.message || "" }
          : { status: "failed", reason: p.message || "" };
      }
    }
    const finished = Object.values(rowState)
      .filter((r) => ["done", "failed", "skipped", "cancelled"].includes(r.status)).length;
    $("progress-stats").textContent =
      t("overallStats", Math.min(finished, p.total), p.total, p.active || 0);
    const now = Date.now();
    if (now - lastProgressRender > 250 || p.phase !== "progress") {
      lastProgressRender = now;
      renderList();
    } else {
      renderProgressRows();
    }
  }

  async function runBatch(indices) {
    // indices: row indices to convert (all when null).
    const subset = indices ? indices.map((i) => jobs[i]) : jobs;
    activeIndexMap = indices || jobs.map((_, i) => i);
    converting = true;
    renderList();
    let results = [];
    try {
      results = await invoke("convert_batch",
        { inputs: subset, outDir: outDir(), options: options() });
    } catch (e) {
      converting = false;
      activeIndexMap = null;
      $("progress-title").textContent = t("convertFailed", e);
      $("cancel-btn").classList.add("hidden");
      $("progress-close").classList.remove("hidden");
      toast(t("convertFailed", e));
      renderList();
      return null;
    }
    converting = false;
    results.forEach((r, i) => {
      const rowIdx = activeIndexMap[i];
      if (rowIdx != null) {
        rowState[rowIdx] = { status: r.status, reason: r.reason,
          percent: r.status === "done" ? 100 : null };
      }
    });
    activeIndexMap = null;
    return results;
  }

  async function finishNotice(results) {
    const s = summarize(results);
    $("progress-fill").style.width = "100%";
    $("progress-percent").textContent = "100%";
    $("progress-title").textContent =
      (s.failed || s.cancelled) ? t("failedTitle") : t("doneTitle");
    $("progress-stats").textContent = t("summary", s);
    $("progress-file-text").textContent = "";
    $("cancel-btn").classList.add("hidden");
    $("progress-close").classList.remove("hidden");
    $("status-line").textContent = t("summary", s);
    renderList();
    const bad = results.filter((r) => r.status !== "done");
    const badHtml = bad.length
      ? t("failedList", bad.map((r) =>
          `<li>${escapeHtml(baseName(r.input))} — ${escapeHtml(r.reason || r.status)}</li>`).join(""))
      : "";
    const choice = await modal(
      (s.failed || s.cancelled) ? t("failedTitle") : t("doneTitle"),
      `<p>${escapeHtml(t("summary", s))}</p>${badHtml}`,
      [{ label: t("closeBtn"), value: null },
       { label: t("openOut"), value: "open", primary: true }]);
    if (choice === "open") openOutputFolder();
    const keep = { ...rowState };
    await refreshPlan();
    rowState = keep;
    renderList();
  }

  async function convert() {
    if (converting) return;
    if (!jobs.length) { toast(t("noFiles")); return; }
    await refreshPlan();
    const readyItems = planItems.filter((i) => i.status === "ready");
    if (!readyItems.length) { toast(t("noneReady")); return; }
    const listHtml = readyItems.map((i) =>
      `<li>${kindIcon(i.kind)} ${escapeHtml(baseName(i.input))} → ` +
      `<span class="${i.renamed ? "renamed" : ""}">${escapeHtml(baseName(i.output))}</span>` +
      ` <span class="muted">(${escapeHtml(dirName(i.output))})</span></li>`).join("");
    const skipped = planItems.length - readyItems.length;
    const ok = await modal(t("confirmTitle"),
      t("confirmBody", listHtml, skipped ? t("confirmSkipped", skipped) : ""),
      [{ label: t("cancelBtn"), value: null },
       { label: t("convertBtn"), value: true, primary: true }]);
    if (ok !== true) return;
    rowState = {};
    mergeMode = false;
    setProgress({ phase: "start", index: 0, total: readyItems.length,
      input: readyItems[0].input, percent: 0, overall_percent: 0, active: 1 });
    const results = await runBatch(null);
    if (results) await finishNotice(results);
  }

  async function retryFailed() {
    if (converting) return;
    const indices = Object.entries(rowState)
      .filter(([, r]) => r.status === "failed" || r.status === "cancelled")
      .map(([i]) => Number(i))
      .filter((i) => planItems[i]?.status === "ready");
    if (!indices.length) return;
    mergeMode = false;
    const results = await runBatch(indices);
    if (results) await finishNotice(results);
  }

  async function merge() {
    if (converting) return;
    await refreshPlan();
    const readyIdx = planItems
      .map((item, i) => [item, i])
      .filter(([item]) => item.status === "ready");
    const kinds = new Set(readyIdx.map(([item]) => item.kind));
    if (readyIdx.length < 2 || kinds.size !== 1 || kinds.has("image")) {
      toast(t("mergeNeed"));
      return;
    }
    const listHtml = readyIdx.map(([item]) =>
      `<li>${kindIcon(item.kind)} ${escapeHtml(baseName(item.input))}</li>`).join("");
    const ok = await modal(t("mergeTitle"),
      t("mergeBody", readyIdx.length, listHtml),
      [{ label: t("cancelBtn"), value: null },
       { label: t("mergeBtn2"), value: true, primary: true }]);
    if (ok !== true) return;
    converting = true;
    mergeMode = true;
    renderList();
    setProgress({ phase: "start", index: 0, total: 1,
      input: readyIdx[0][0].input, percent: 0, overall_percent: 0, active: 1 });
    let result = null;
    try {
      result = await invoke("merge_files", {
        inputs: readyIdx.map(([, i]) => jobs[i]),
        outDir: outDir(), options: options(),
      });
    } catch (e) {
      toast(t("convertFailed", e));
    }
    converting = false;
    mergeMode = false;
    if (result) await finishNotice([result]);
    else renderList();
  }

  async function openOutputFolder() {
    if (!hasTauri) return;
    const firstOut = planItems.find((i) => i.output)?.output;
    const target = settings.sameFolder
      ? (firstOut ? dirName(firstOut) : "")
      : outDir();
    try { await invoke("open_folder", { path: target || "~" }); }
    catch (e) { toast(String(e)); }
  }

  /* ---------- presets ---------- */
  function presetSnapshot() {
    const { theme, lang, presets, presetName, ...rest } = settings;
    return { ...rest };
  }
  function refreshPresetList() {
    const sel = $("preset-sel");
    sel.innerHTML = `<option value="">${escapeHtml(t("presetNone"))}</option>` +
      Object.keys(settings.presets || {}).sort().map((name) =>
        `<option value="${escapeHtml(name)}" ${name === settings.presetName ? "selected" : ""}>${escapeHtml(name)}</option>`).join("");
  }
  async function presetSave() {
    presetSave._name = "";
    const ok = await modal(t("presetNameTitle"),
      `<div class="modal-form"><label>${escapeHtml(t("presetNameTitle"))}</label>` +
      `<input id="preset-name" placeholder="${escapeHtml(t("presetNamePh"))}"></div>`,
      [{ label: t("cancelBtn"), value: null },
       { label: t("presetSave"), value: true, primary: true }]);
    const name = (presetSave._name || "").trim();
    if (ok !== true || !name) return;
    settings.presets = settings.presets || {};
    settings.presets[name] = presetSnapshot();
    settings.presetName = name;
    saveSettings();
    refreshPresetList();
    toast(t("presetSaved", name));
  }
  function applyPreset(name) {
    const snap = (settings.presets || {})[name];
    if (!snap) return;
    settings = { ...settings, ...snap, presetName: name };
    saveSettings();
    bindOptions();
    refreshPresetList();
    refreshPlan();
  }

  /* ---------- menus / language / theme ---------- */
  function applyLang() {
    document.documentElement.lang = settings.lang;
    document.querySelectorAll("[data-i18n]").forEach((el) => {
      el.textContent = t(el.dataset.i18n);
    });
    document.querySelectorAll("[data-i18n-ph]").forEach((el) => {
      el.placeholder = t(el.dataset.i18nPh);
    });
    $("lang-btn").textContent = t("language");
    buildMenus();
    refreshPresetList();
    renderList();
  }
  function clearAll() {
    jobs = []; rowState = {}; refreshPlan(); toast(t("cleared"));
  }
  function menuItems(name) {
    if (name === "file") return [
      [t("addFiles"), "Ctrl+O", pickAndAdd],
      [t("addFolder"), "", pickFolderAndAdd],
      [t("clearList"), "", clearAll],
      null,
      [t("quit"), "", () => hasTauri && invoke("quit_app").catch(() => {})],
    ];
    if (name === "edit") return [
      [t("clearList"), "", clearAll],
      [t("retryBtn"), "", retryFailed],
    ];
    if (name === "tools") return [
      [t("convert"), "Ctrl+Enter", convert],
      [t("mergeBtn"), "", merge],
      [t("openFolder"), "", openOutputFolder],
    ];
    return [
      [t("aboutMenu"), "", () => modal(t("aboutMenu"),
        `<p>${escapeHtml(t("about")).replace(/\n/g, "<br>")}</p>`,
        [{ label: t("closeBtn"), value: null, primary: true }])],
      [t("shortcutsMenu"), "", () => modal(t("shortcutsMenu"),
        `<p>${escapeHtml(t("shortcuts"))}</p>`,
        [{ label: t("closeBtn"), value: null, primary: true }])],
    ];
  }
  function buildMenus() {
    document.querySelectorAll(".menu").forEach((menu) => {
      const pop = menu.querySelector(".menu-pop");
      pop.innerHTML = "";
      for (const item of menuItems(menu.dataset.menu)) {
        if (!item) {
          const sep = document.createElement("div"); sep.className = "sep";
          pop.appendChild(sep); continue;
        }
        const btn = document.createElement("button");
        btn.innerHTML = `<span>${escapeHtml(item[0])}</span>` +
          (item[1] ? `<span class="hint">${escapeHtml(item[1])}</span>` : "");
        btn.onclick = () => { pop.classList.add("hidden"); item[2](); };
        pop.appendChild(btn);
      }
      menu.querySelector(".menu-btn").onclick = (e) => {
        e.stopPropagation();
        const wasHidden = pop.classList.contains("hidden");
        document.querySelectorAll(".menu-pop")
          .forEach((p) => p.classList.add("hidden"));
        if (wasHidden) pop.classList.remove("hidden");
      };
    });
  }
  document.addEventListener("click", () =>
    document.querySelectorAll(".menu-pop")
      .forEach((p) => p.classList.add("hidden")));

  function applyTheme() {
    document.documentElement.setAttribute("data-theme", settings.theme);
    $("theme-sel").value = settings.theme;
  }

  function bindOptions() {
    const map = [["opt-image", "imageFormat"], ["opt-audio", "audioFormat"],
      ["opt-video", "videoFormat"], ["opt-quality", "quality"],
      ["opt-gpu", "gpu"]];
    for (const [id, key] of map) {
      $(id).value = settings[key];
      $(id).onchange = () => {
        settings[key] = $(id).value; saveSettings(); refreshPlan();
      };
    }
    $("opt-height").value = String(settings.videoHeight || 0);
    $("opt-height").onchange = () => {
      settings.videoHeight = Number($("opt-height").value) || 0;
      saveSettings(); refreshPlan();
    };
    $("opt-concurrency").value = String(settings.concurrency || 4);
    $("opt-concurrency").onchange = () => {
      settings.concurrency = Number($("opt-concurrency").value) || 4;
      saveSettings();
    };
    $("opt-stream-copy").checked = !!settings.streamCopy;
    $("opt-stream-copy").onchange = () => {
      settings.streamCopy = $("opt-stream-copy").checked; saveSettings();
    };
    const numBind = (id, key) => {
      $(id).value = settings[key] || "";
      $(id).onchange = () => {
        settings[key] = Number($(id).value) || 0; saveSettings();
      };
    };
    numBind("opt-trim-start", "trimStart");
    numBind("opt-trim-end", "trimEnd");
    numBind("opt-target-size", "targetSizeMb");
    $("keep-structure").checked = !!settings.keepStructure;
    $("keep-structure").onchange = () => {
      settings.keepStructure = $("keep-structure").checked;
      saveSettings(); refreshPlan();
    };
    $("same-folder").checked = !!settings.sameFolder;
    $("out-dir").value = settings.outDir || "";
    const syncOut = () => {
      $("out-dir").disabled = settings.sameFolder;
      $("pick-out-btn").disabled = settings.sameFolder;
    };
    syncOut();
    $("same-folder").onchange = () => {
      settings.sameFolder = $("same-folder").checked;
      saveSettings(); syncOut(); refreshPlan();
    };
    $("out-dir").onchange = () => {
      settings.outDir = $("out-dir").value.trim();
      saveSettings(); refreshPlan();
    };
    $("pick-out-btn").onclick = async () => {
      if (!hasTauri) return;
      try {
        const picked = await invoke("pick_folder",
          { current: settings.outDir || "" });
        if (picked) {
          settings.outDir = picked;
          $("out-dir").value = picked;
          saveSettings(); refreshPlan();
        }
      } catch (e) { toast(t("pickFailed", e)); }
    };
    $("preset-sel").onchange = () => {
      const name = $("preset-sel").value;
      if (name) applyPreset(name);
    };
    $("preset-save").onclick = presetSave;
    $("preset-del").onclick = () => {
      const name = $("preset-sel").value;
      if (name && settings.presets) {
        delete settings.presets[name];
        if (settings.presetName === name) settings.presetName = "";
        saveSettings(); refreshPresetList();
      }
    };
  }

  async function init() {
    const sel = $("theme-sel");
    for (const name of THEMES) {
      const opt = document.createElement("option");
      opt.value = name; opt.textContent = THEME_LABELS[name] || name;
      sel.appendChild(opt);
    }
    sel.onchange = () => {
      settings.theme = sel.value; applyTheme(); saveSettings();
    };
    $("lang-btn").onclick = () => {
      settings.lang = settings.lang === "ko" ? "en" : "ko";
      saveSettings(); applyLang();
    };
    $("add-btn").onclick = pickAndAdd;
    $("add-folder-btn").onclick = pickFolderAndAdd;
    $("clear-btn").onclick = clearAll;
    $("merge-btn").onclick = merge;
    $("retry-btn").onclick = retryFailed;
    $("convert-btn").onclick = convert;
    $("cancel-btn").onclick = () => {
      if (hasTauri) invoke("cancel_convert").catch(() => {});
    };
    $("progress-close").onclick = () =>
      $("progress-wrap").classList.add("hidden");
    $("open-out-btn").onclick = openOutputFolder;
    document.addEventListener("keydown", (e) => {
      if (e.ctrlKey && e.key.toLowerCase() === "o") {
        e.preventDefault(); pickAndAdd();
      } else if (e.ctrlKey && e.key === "Enter") {
        e.preventDefault(); convert();
      }
    });
    document.addEventListener("dragover", (e) => e.preventDefault());
    document.addEventListener("drop", (e) => e.preventDefault());

    if (hasTauri) {
      try { settings = { ...settings, ...(await invoke("load_settings")) }; }
      catch (e) { /* keep defaults */ }
      if (!THEMES.includes(settings.theme)) settings.theme = "caramel";
      try {
        const st = await invoke("ffmpeg_status");
        ffmpegOk = !!st.found;
        if (!ffmpegOk) {
          const bar = $("ffmpeg-bar");
          bar.innerHTML = t("ffmpegMissing", escapeHtml(st.hint || "ffmpeg"));
          bar.classList.remove("hidden");
        }
      } catch (e) { /* best-effort */ }
      invoke("gpu_status").then((g) => {
        $("gpu-note").textContent = g.available?.length
          ? t("gpuFound", g.available.join(", ").toUpperCase())
          : t("gpuNone");
      }).catch(() => {});
      if (window.__TAURI__?.event?.listen) {
        window.__TAURI__.event.listen("convert-progress", (ev) => {
          if (converting) setProgress(ev.payload || {});
        });
        window.__TAURI__.event.listen("tauri://drag-enter", () =>
          $("app").classList.add("drag-over"));
        window.__TAURI__.event.listen("tauri://drag-leave", () =>
          $("app").classList.remove("drag-over"));
        window.__TAURI__.event.listen("tauri://drag-drop", (ev) => {
          $("app").classList.remove("drag-over");
          const paths = ev.payload?.paths || [];
          if (paths.length && !converting) addFiles(paths);
        });
      }
    }
    applyTheme();
    bindOptions();
    applyLang();
    if (hasTauri) {
      try {
        const initial = await invoke("initial_files");
        if (initial?.length) await addFiles(initial);
      } catch (e) { /* none */ }
    }
    // Demo seed for screenshots / headless preview (?demo=1).
    if (new URLSearchParams(location.search).has("demo")) {
      settings.lang = "ko";
      settings.presets = { "유튜브 720p": {}, "음악 MP3": {} };
      settings.presetName = "유튜브 720p";
      await addJobs([
        { ...simpleJob("/home/user/영상/여행.mp4"), rel_dir: "영상" },
        { ...simpleJob("/home/user/영상/브이로그.mov"), rel_dir: "영상" },
        { ...simpleJob("/home/user/음악/노래.flac"), rel_dir: "음악" },
        { ...simpleJob("/home/user/사진/풍경.png"), rel_dir: "사진" },
        { ...simpleJob("/home/user/영상/강의.mkv"), rel_dir: "영상" },
      ]);
      probeMap["/home/user/영상/여행.mp4"] =
        { duration_us: 754_000_000, width: 1920, height: 1080, video_codec: "h264", audio_codec: "aac" };
      probeMap["/home/user/영상/브이로그.mov"] =
        { duration_us: 326_000_000, width: 1280, height: 720, video_codec: "hevc", audio_codec: "aac" };
      probeMap["/home/user/음악/노래.flac"] =
        { duration_us: 214_000_000, audio_codec: "flac" };
      planItems.forEach((item, i) => { item.size = [812, 340, 28, 6, 1204][i] * 1048576; });
      rowState = {
        0: { status: "converting", percent: 62, speed: 3.4, elapsed: 41, eta: 25, outBytes: 512 * 1048576 },
        1: { status: "converting", percent: 35, speed: 2.1, elapsed: 41, eta: 76, outBytes: 118 * 1048576 },
        2: { status: "done", percent: 100 },
        3: { status: "converting", percent: 88, speed: 0, elapsed: 3, eta: 1, outBytes: 4 * 1048576 },
      };
      converting = true;
      applyLang();
      setProgress({ phase: "progress", index: 0, total: 5,
        input: "/home/user/영상/여행.mp4", percent: 62,
        overall_percent: 47, active: 3, speed: 3.4,
        elapsed_sec: 41, eta_sec: 25, out_bytes: 512 * 1048576 });
      $("gpu-note").textContent = t("gpuFound", "VAAPI");
      renderList();
    }
    if (!new URLSearchParams(location.search).has("demo")) await refreshPlan();
    updateMemory(); setInterval(updateMemory, 15000);
  }
  async function updateMemory() {
    if (!hasTauri || document.hidden) return;
    try {
      const mb = await invoke("memory_usage");
      $("version").textContent = `omaconvert-v3 · v0.3.0 · ${mb}MB`;
    } catch (e) { /* keep plain version */ }
  }
  init();
}
