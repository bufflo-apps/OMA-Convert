"use strict";
/* OMA-Convert v1 frontend.
   Adding files only builds a preview plan (input -> output, numbered
   instead of overwriting). Conversion starts only from the Convert
   button, after a preview + confirm. Progress window shows per-file
   and overall percent; done/failed always ends with a notice. */

const THEMES = ["black", "dark-green", "navy", "dark-gray", "caramel",
  "light-gray", "slate", "beige-pink", "lavender", "clean-white"];
const THEME_LABELS = {
  black: "Black", "dark-green": "Dark Green", navy: "Navy",
  "dark-gray": "Dark Gray", caramel: "Cafe Caramel",
  "light-gray": "Light Gray", slate: "Slate Blue",
  "beige-pink": "Beige Pink", lavender: "Lavender",
  "clean-white": "Clean White",
};
const IMAGE_INPUTS = ["png", "jpg", "jpeg", "webp", "bmp", "gif", "tif", "tiff", "avif", "heic"];
const AUDIO_INPUTS = ["mp3", "wav", "ogg", "oga", "flac", "m4a", "aac", "opus", "wma", "aiff", "aif", "amr"];
const VIDEO_INPUTS = ["mp4", "webm", "mkv", "mov", "avi", "m4v", "mpg", "mpeg", "wmv", "flv", "ts", "m2ts", "3gp", "ogv", "vob"];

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
/* Add paths without duplicates, keeping order. */
function dedupePaths(existing, added) {
  const seen = new Set(existing);
  const out = [...existing];
  for (const p of added || []) {
    if (p && !seen.has(p)) { seen.add(p); out.push(p); }
  }
  return out;
}
/* Overall percent from finished count + current file percent
   (null current = unknown, counts as 0 for the overall bar). */
function overallPercent(doneCount, total, currentPercent) {
  if (!total) return 0;
  const cur = currentPercent == null ? 0
    : Math.min(100, Math.max(0, currentPercent)) / 100;
  return Math.min(100, Math.round(((doneCount + cur) / total) * 1000) / 10);
}
/* Counts for the summary line / done notice. */
function summarize(results) {
  const s = { done: 0, failed: 0, skipped: 0, cancelled: 0 };
  for (const r of results || []) {
    if (s[r.status] != null) s[r.status]++;
  }
  return s;
}

const STR = {
  en: {
    menuFile: "File", menuEdit: "Edit", menuTools: "Tools", menuHelp: "Help",
    theme: "Theme", addFiles: "＋ Add files", clearList: "Clear list",
    dropHint: "or drop image / audio / video files onto this window",
    optImage: "🖼 Image →", optAudio: "🎵 Audio →", optVideo: "🎬 Video →",
    optHeight: "Video size", heightOrig: "Original", optQuality: "Quality",
    qHigh: "High", qMedium: "Medium", qSmall: "Small file",
    sameFolder: "Save in the same folder as each source",
    outDirPh: "Output folder", pickFolder: "Choose folder…",
    openFolder: "Open output folder",
    colInput: "Input", colOutput: "Output (preview)", colSize: "Size",
    colStatus: "Status",
    emptyNote: "No files yet. Add files or drop them here — nothing converts until you press Convert.",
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
    convertingTitle: (i, total, name) => `Converting ${i} / ${total} — ${name}`,
    overallStats: (done, total) => `Finished ${done} / ${total}`,
    doneTitle: "Done ✓", failedTitle: "Finished with failures",
    summary: (s) => `Done ${s.done} · Failed ${s.failed} · Skipped ${s.skipped} · Cancelled ${s.cancelled}`,
    failedList: (list) => `<p class="bad">Failed / skipped:</p><ul>${list}</ul>`,
    openOut: "Open output folder",
    cleared: "List cleared.", added: (n) => `${n} file(s) added — check the preview, then press Convert.`,
    removeTitle: "Remove from list",
    quit: "Quit", aboutMenu: "About", shortcutsMenu: "Shortcuts",
    themeMenu: "Theme", language: "한국어",
    about: "OMA-Convert v1 — image / audio / video format converter (Format Factory-style core).\nImage: PNG/JPG/WebP/BMP · Audio: MP3/WAV/OGG/FLAC/M4A · Video: MP4/WebM/MKV (size + quality).\nUses ffmpeg. Nothing converts automatically; outputs are numbered instead of overwriting.",
    shortcuts: "Ctrl+O add files · Delete remove selected row button · Ctrl+Enter convert",
    pickFailed: (e) => `File picker failed: ${e}`,
    convertFailed: (e) => `Conversion could not start: ${e}`,
  },
  ko: {
    menuFile: "파일", menuEdit: "편집", menuTools: "도구", menuHelp: "도움말",
    theme: "테마", addFiles: "＋ 파일 추가", clearList: "목록 비우기",
    dropHint: "또는 이미지/오디오/동영상 파일을 이 창에 끌어다 놓으세요",
    optImage: "🖼 이미지 →", optAudio: "🎵 오디오 →", optVideo: "🎬 동영상 →",
    optHeight: "동영상 크기", heightOrig: "원본", optQuality: "품질",
    qHigh: "높음", qMedium: "보통", qSmall: "작은 파일",
    sameFolder: "원본과 같은 폴더에 저장",
    outDirPh: "출력 폴더", pickFolder: "폴더 선택…",
    openFolder: "출력 폴더 열기",
    colInput: "입력", colOutput: "출력 (미리보기)", colSize: "크기",
    colStatus: "상태",
    emptyNote: "아직 파일이 없어요. 파일을 추가하거나 끌어다 놓으세요 — Convert를 누르기 전에는 아무것도 변환되지 않아요.",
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
    convertingTitle: (i, total, name) => `변환 중 ${i} / ${total} — ${name}`,
    overallStats: (done, total) => `끝난 파일 ${done} / ${total}`,
    doneTitle: "완료 ✓", failedTitle: "실패가 있어요",
    summary: (s) => `완료 ${s.done} · 실패 ${s.failed} · 건너뜀 ${s.skipped} · 취소 ${s.cancelled}`,
    failedList: (list) => `<p class="bad">실패/건너뜀:</p><ul>${list}</ul>`,
    openOut: "출력 폴더 열기",
    cleared: "목록을 비웠어요.", added: (n) => `${n}개 추가했어요 — 미리보기를 확인하고 변환을 누르세요.`,
    removeTitle: "목록에서 빼기",
    quit: "종료", aboutMenu: "정보", shortcutsMenu: "단축키",
    themeMenu: "테마", language: "English",
    about: "OMA-Convert v1 — 이미지/오디오/동영상 형식 변환 (Format Factory 핵심만).\n이미지 PNG/JPG/WebP/BMP · 오디오 MP3/WAV/OGG/FLAC/M4A · 동영상 MP4/WebM/MKV (크기·품질 선택).\nffmpeg를 사용해요. 자동 변환은 없고, 덮어쓰는 대신 번호를 붙여요.",
    shortcuts: "Ctrl+O 파일 추가 · Ctrl+Enter 변환",
    pickFailed: (e) => `파일 선택 실패: ${e}`,
    convertFailed: (e) => `변환을 시작하지 못했어요: ${e}`,
  },
};

if (typeof module !== "undefined" && module.exports) {
  module.exports = { THEMES, escapeHtml, baseName, dirName, extOf, kindOf,
    fmtBytes, dedupePaths, overallPercent, summarize };
}

/* ---------- app (browser only) ---------- */
if (typeof document !== "undefined") {
  const $ = (id) => document.getElementById(id);
  const hasTauri = !!window.__TAURI__?.core?.invoke;
  const invoke = (cmd, args) => window.__TAURI__.core.invoke(cmd, args || {});
  let settings = { theme: "caramel", lang: "en", imageFormat: "jpg",
    audioFormat: "mp3", videoFormat: "mp4", videoHeight: 0,
    quality: "medium", sameFolder: true, outDir: "" };
  let files = [];        // input paths, in order
  let planItems = [];    // preview from the backend, same order
  let rowState = {};     // input -> {status, percent, reason}
  let converting = false;
  let ffmpegOk = true;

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
    };
  }
  function outDir() {
    return settings.sameFolder ? "" : ($("out-dir").value.trim() || settings.outDir || "");
  }

  /* Local fallback plan (headless preview without Tauri): same naming
     idea, but existence numbering is the backend's job. */
  function localPlan() {
    const target = { image: settings.imageFormat, audio: settings.audioFormat,
      video: settings.videoFormat };
    return files.map((input) => {
      const kind = kindOf(input);
      if (!kind) return { input, output: "", kind: "", target: "", size: 0,
        status: "unsupported", renamed: false, reason: "" };
      const stem = baseName(input).replace(/\.[^.]*$/, "");
      const dir = settings.sameFolder ? dirName(input) : (outDir() || dirName(input));
      return { input, output: `${dir}/${stem}.${target[kind]}`, kind,
        target: target[kind], size: 0, status: "ready", renamed: false, reason: "" };
    });
  }

  async function refreshPlan() {
    if (hasTauri && files.length) {
      try {
        planItems = await invoke("plan_convert",
          { inputs: files, outDir: outDir(), options: options() });
      } catch (e) { planItems = localPlan(); }
    } else {
      planItems = localPlan();
    }
    renderList();
  }

  function statusText(item) {
    const rs = rowState[item.input];
    if (rs) {
      if (rs.status === "converting") {
        return rs.percent == null ? t("stConverting")
          : `${t("stConverting")} ${Math.round(rs.percent)}%`;
      }
      if (rs.status === "done") return t("stDone");
      if (rs.status === "failed") return `${t("stFailed")}: ${rs.reason || ""}`;
      if (rs.status === "skipped") return `${t("stSkipped")}: ${rs.reason || ""}`;
      if (rs.status === "cancelled") return t("stCancelled");
    }
    if (item.status === "ready") return item.renamed ? t("stRenamed") : t("stReady");
    if (item.status === "unsupported") return t("stUnsupported");
    if (item.status === "missing") return t("stMissing");
    return item.status;
  }
  function statusClass(item) {
    const rs = rowState[item.input];
    if (rs) return rs.status;
    return item.status === "ready" && item.renamed ? "renamed" : item.status;
  }

  function renderList() {
    const list = $("file-list");
    list.innerHTML = "";
    $("empty-note").classList.toggle("hidden", files.length > 0);
    const ready = planItems.filter((i) => i.status === "ready").length;
    $("count-label").textContent = files.length ? t("count", files.length, ready) : "";
    $("convert-btn").disabled = converting || !ready || !ffmpegOk;
    planItems.forEach((item, idx) => {
      const row = document.createElement("div");
      row.className = "file-row";
      const rs = rowState[item.input];
      const mini = rs?.status === "converting"
        ? `<div class="mini-bar"><div class="mini-fill${rs.percent == null ? " indeterminate" : ""}" style="width:${rs.percent ?? 0}%"></div></div>`
        : "";
      row.innerHTML =
        `<span class="kind">${kindIcon(item.kind)}</span>` +
        `<span><div class="name" title="${escapeHtml(item.input)}">${escapeHtml(baseName(item.input))}</div>` +
        `<div class="dir">${escapeHtml(dirName(item.input))}</div></span>` +
        `<span class="arrow">→</span>` +
        (item.output
          ? `<span><div class="name" title="${escapeHtml(item.output)}">${escapeHtml(baseName(item.output))}<span class="badge">${escapeHtml(item.target.toUpperCase())}</span></div>` +
            `<div class="dir">${escapeHtml(dirName(item.output))}</div></span>`
          : `<span class="muted">—</span>`) +
        `<span class="size">${item.size ? fmtBytes(item.size) : ""}</span>` +
        `<span class="status ${statusClass(item)}" title="${escapeHtml(statusText(item))}">${escapeHtml(statusText(item))}${mini}</span>` +
        `<button class="remove-btn" title="${escapeHtml(t("removeTitle"))}" ${converting ? "disabled" : ""}>✕</button>`;
      row.querySelector(".remove-btn").onclick = () => {
        files.splice(idx, 1);
        delete rowState[item.input];
        refreshPlan();
      };
      list.appendChild(row);
    });
  }

  async function addFiles(paths) {
    const before = files.length;
    files = dedupePaths(files, paths);
    if (files.length > before) toast(t("added", files.length - before));
    await refreshPlan();
  }

  async function pickAndAdd() {
    if (!hasTauri) return;
    try {
      const picked = await invoke("pick_files",
        { current: settings.outDir || "" });
      if (picked?.length) await addFiles(picked);
    } catch (e) { toast(t("pickFailed", e)); }
  }

  function setProgress(p) {
    $("progress-wrap").classList.remove("hidden");
    $("progress-close").classList.add("hidden");
    $("cancel-btn").classList.remove("hidden");
    const overall = Math.round((p.overall_percent ?? 0) * 10) / 10;
    $("progress-fill").style.width = `${overall}%`;
    $("progress-percent").textContent = `${overall}%`;
    const name = p.input ? baseName(p.input) : "";
    if (p.phase === "start" || p.phase === "progress") {
      $("progress-title").textContent =
        t("convertingTitle", p.index + 1, p.total, name);
      const fill = $("progress-file-fill");
      if (p.percent == null) {
        fill.classList.add("indeterminate"); fill.style.width = "";
        $("progress-file-text").textContent = name;
      } else {
        fill.classList.remove("indeterminate");
        fill.style.width = `${p.percent}%`;
        $("progress-file-text").textContent =
          `${name} · ${Math.round(p.percent)}%`;
      }
      rowState[p.input] = { status: "converting", percent: p.percent };
    } else if (p.phase === "file-done" || p.phase === "file-failed") {
      rowState[p.input] = p.phase === "file-done"
        ? { status: "done", percent: 100 }
        : { status: "failed", reason: p.message || "" };
      $("progress-file-fill").classList.remove("indeterminate");
      $("progress-file-fill").style.width = p.phase === "file-done" ? "100%" : "0";
      $("progress-file-text").textContent = name;
    }
    $("progress-stats").textContent =
      t("overallStats", Math.min(p.index + (p.phase.startsWith("file-") ? 1 : 0), p.total), p.total);
    renderList();
  }

  async function convert() {
    if (converting) return;
    if (!files.length) { toast(t("noFiles")); return; }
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

    converting = true;
    rowState = {};
    renderList();
    setProgress({ phase: "start", index: 0, total: readyItems.length,
      input: readyItems[0].input, percent: null, overall_percent: 0 });
    let results = [];
    try {
      results = await invoke("convert_batch",
        { inputs: files, outDir: outDir(), options: options() });
    } catch (e) {
      converting = false;
      $("progress-title").textContent = t("convertFailed", e);
      $("cancel-btn").classList.add("hidden");
      $("progress-close").classList.remove("hidden");
      toast(t("convertFailed", e));
      renderList();
      return;
    }
    converting = false;
    for (const r of results) {
      rowState[r.input] = { status: r.status, reason: r.reason,
        percent: r.status === "done" ? 100 : null };
    }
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
    // Completion / failure notice: never ends silently.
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
    await refreshPlan();
    // Keep done/failed marks visible after the re-plan.
    for (const r of results) {
      rowState[r.input] = { status: r.status, reason: r.reason,
        percent: r.status === "done" ? 100 : null };
    }
    renderList();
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
    renderList();
  }
  function menuItems(name) {
    if (name === "file") return [
      [t("addFiles"), "Ctrl+O", pickAndAdd],
      [t("clearList"), "", () => { files = []; rowState = {}; refreshPlan(); toast(t("cleared")); }],
      null,
      [t("quit"), "", () => hasTauri && invoke("quit_app").catch(() => {})],
    ];
    if (name === "edit") return [
      [t("clearList"), "", () => { files = []; rowState = {}; refreshPlan(); }],
    ];
    if (name === "tools") return [
      [t("openFolder"), "", openOutputFolder],
      [t("convert"), "Ctrl+Enter", convert],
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
      ["opt-video", "videoFormat"], ["opt-quality", "quality"]];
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
    $("clear-btn").onclick = () => {
      files = []; rowState = {}; refreshPlan(); toast(t("cleared"));
    };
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
      } catch (e) { /* status check is best-effort */ }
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
    await refreshPlan();
    updateMemory(); setInterval(updateMemory, 15000);
  }
  async function updateMemory() {
    if (!hasTauri || document.hidden) return;
    try {
      const mb = await invoke("memory_usage");
      $("version").textContent = `omaconvert-v2 · v0.2.0 · ${mb}MB`;
    } catch (e) { /* keep plain version */ }
  }
  init();
}
