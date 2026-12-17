(function () {
  const R = window.REI;
  const esc = (v) => R.escapeHtml(v == null ? "" : String(v));
  const CACHE_NAME = "antrian-tv-videos-v1";
  const CACHED_KEY = "antrian_tv_cached_videos";
  const SHORT_MONTHS = ["Jan", "Feb", "Mar", "Apr", "Mei", "Jun", "Jul", "Agu", "Sep", "Okt", "Nov", "Des"];

  function kioskBackground() {
    return `<div aria-hidden="true" class="pointer-events-none fixed inset-0 overflow-hidden"><div class="absolute -left-56 -top-96 h-[820px] w-[820px] rounded-full" style="background: radial-gradient(circle, rgba(146,128,238,0.22) 0%, rgba(146,128,238,0.08) 40%, rgba(146,128,238,0) 70%)"></div><div class="absolute -bottom-80 -right-60 h-[860px] w-[860px] rounded-full" style="background: radial-gradient(circle, rgba(225,193,98,0.24) 0%, rgba(225,193,98,0.08) 40%, rgba(225,193,98,0) 70%)"></div><svg class="h-full w-full" viewBox="0 0 1280 800" preserveAspectRatio="xMidYMid slice"><defs><pattern id="bgKawungKiosk" width="72" height="72" patternUnits="userSpaceOnUse"><g fill="none" stroke="#b78e1a" stroke-width="1.2"><ellipse cx="36" cy="17" rx="8" ry="14"></ellipse><ellipse cx="36" cy="55" rx="8" ry="14"></ellipse><ellipse cx="17" cy="36" rx="14" ry="8"></ellipse><ellipse cx="55" cy="36" rx="14" ry="8"></ellipse><circle cx="0" cy="0" r="3"></circle><circle cx="72" cy="0" r="3"></circle><circle cx="0" cy="72" r="3"></circle><circle cx="72" cy="72" r="3"></circle></g><circle cx="36" cy="36" r="2.5" fill="#b78e1a"></circle></pattern><radialGradient id="bgKawungFadeG" cx="58%" cy="56%" r="72%"><stop offset="0" stop-color="#000"></stop><stop offset=".38" stop-color="#2a2a2a"></stop><stop offset="1" stop-color="#fff"></stop></radialGradient><mask id="bgKawungMask"><rect width="1280" height="800" fill="url(#bgKawungFadeG)"></rect></mask></defs><rect width="1280" height="800" fill="url(#bgKawungKiosk)" opacity=".32" mask="url(#bgKawungMask)"></rect></svg></div>`;
  }

  const tvStyles = `
@keyframes tvCallIn { 0% { opacity: 0; transform: translateY(14px) scale(0.96); } 60% { opacity: 1; } 100% { opacity: 1; transform: none; } }
@keyframes tvRingPulse { 0% { box-shadow: 0 0 0 0 rgba(114,85,215,0.35), 0 16px 48px rgba(15,5,44,0.06); } 100% { box-shadow: 0 0 0 24px rgba(114,85,215,0), 0 16px 48px rgba(15,5,44,0.06); } }
.tv-v1-glass { background: rgba(255,255,255,0.6); -webkit-backdrop-filter: blur(32px) saturate(160%); backdrop-filter: blur(32px) saturate(160%); border: 1px solid rgba(255,255,255,0.85); box-shadow: 0 16px 48px rgba(15,5,44,0.06), inset 0 1px 0 rgba(255,255,255,0.9); }
.tv-v1-navbar { background: rgba(255,255,255,0.28); -webkit-backdrop-filter: blur(16px) saturate(140%); backdrop-filter: blur(16px) saturate(140%); }
.tv-v1-ring { animation: tvRingPulse 1.4s ease-out 2; }
.tv-v1-call { animation: tvCallIn 0.7s cubic-bezier(0.2,0.8,0.2,1) both; }
@keyframes tvRowIn { from { opacity: 0; transform: translateY(14px); } to { opacity: 1; transform: none; } }
@keyframes tvChartDraw { from { stroke-dashoffset: 1000; } to { stroke-dashoffset: 0; } }
@keyframes tvSwapGold { 0% { box-shadow: 0 0 0 0 rgba(225,193,98,0.55), 0 16px 48px rgba(15,5,44,0.06), inset 0 1px 0 rgba(255,255,255,0.9); } 100% { box-shadow: 0 0 0 20px rgba(225,193,98,0), 0 16px 48px rgba(15,5,44,0.06), inset 0 1px 0 rgba(255,255,255,0.9); } }
.tv-row-in { animation: tvRowIn 0.55s cubic-bezier(0.2,0.8,0.2,1) both; }
.tv-chart-draw { stroke-dasharray: 1000; animation: tvChartDraw 1.6s cubic-bezier(0.4,0,0.2,1) 0.55s both; }
.tv-v1-swap { animation: tvSwapGold 1.2s ease-out 0.2s both; }
[data-tv-shell], [data-tv-queue], [data-tv-buyback], [data-tv-video-slot], [data-tv-karat-slot] { display: contents; }
[data-tv-banners]:empty { display: none; }
@media (prefers-reduced-motion: reduce) { .tv-v1-ring, .tv-v1-call, .tv-row-in, .tv-chart-draw, .tv-v1-swap { animation: none; } }
@media (min-width: 768px) {
  .tv-target-root { height: 100dvh; min-height: 0; }
  .tv-target-header { min-height: clamp(48px, 7.2dvh, 104px); padding-block: clamp(4px, 0.75dvh, 14px); }
  .tv-target-header-inner { max-width: none; padding-inline: clamp(16px, 2.5vw, 64px); }
  .tv-target-brand { gap: clamp(6px, 0.7vw, 12px); }
  .tv-target-brand-mark { height: clamp(26px, 3.8dvh, 56px); width: clamp(26px, 3.8dvh, 56px); }
  .tv-target-brand-name { font-size: clamp(11px, 1.5dvh, 22px); }
  .tv-target-header-tools { gap: clamp(8px, 1vw, 20px); }
  .tv-target-clock { gap: clamp(8px, 1vw, 20px); font-size: clamp(10px, 1.35dvh, 18px); }
  .tv-target-time { font-size: clamp(16px, 2.45dvh, 40px); }
  .tv-target-content { max-width: none; gap: clamp(8px, 1.25dvh, 24px); padding: clamp(8px, 1.35dvh, 32px) clamp(16px, 2.5vw, 64px) clamp(10px, 1.6dvh, 40px); }
  .tv-target-title-row h1 { font-size: clamp(14px, 2.2dvh, 32px); line-height: 1.25; }
  .tv-target-title-row p { font-size: clamp(10px, 1.35dvh, 18px); line-height: 1.35; }
  .tv-target-grid { grid-template-columns: clamp(250px, 31vw, 600px) minmax(0, 1fr); gap: clamp(12px, 1.75vw, 40px); min-height: 0; }
  .tv-target-left { display: grid; grid-template-rows: minmax(0, 1fr) clamp(210px, 28dvh, 330px); gap: clamp(8px, 1.3dvh, 20px); min-height: 0; }
  .tv-target-right { display: grid; grid-template-rows: minmax(0, 1fr) clamp(210px, 28dvh, 330px); gap: clamp(8px, 1.3dvh, 20px); min-height: 0; }
  .tv-target-queue { min-height: 0; gap: clamp(8px, 1.35dvh, 24px); padding: clamp(12px, 1.65dvh, 28px) clamp(14px, 1.6vw, 36px); border-radius: clamp(16px, 2.2dvh, 32px); }
  .tv-target-ticket-label { font-size: clamp(12px, 1.7dvh, 22px); }
  .tv-target-ticket-code { margin-top: clamp(2px, 0.35dvh, 6px); font-size: clamp(3.3rem, 9.8dvh, 9.5rem); }
  .tv-target-counter { margin-top: clamp(4px, 0.55dvh, 10px); gap: clamp(6px, 0.8vw, 14px); font-size: clamp(1.1rem, 2.5dvh, 2.5rem); }
  .tv-target-empty-call { margin-top: clamp(4px, 0.5dvh, 8px); font-size: clamp(0.8rem, 1.55dvh, 1.25rem); }
  .tv-target-counter-rule { width: clamp(14px, 1.6vw, 32px); }
  .tv-target-queue-list { gap: clamp(12px, 1.9dvh, 26px); padding-top: clamp(14px, 2.2dvh, 30px); padding-bottom: clamp(4px, 0.8dvh, 14px); }
  .tv-target-section-title { font-size: clamp(10px, 1.2dvh, 15px); }
  .tv-target-waiting-badge { height: clamp(20px, 2.2dvh, 28px); padding-inline: clamp(8px, 0.7vw, 12px); font-size: clamp(10px, 1.15dvh, 15px); }
  .tv-target-ticket-list { gap: clamp(10px, 1.4vw, 32px); }
  .tv-target-queue-code { font-size: clamp(0.95rem, 2.05dvh, 1.75rem); }
  .tv-target-buyback { height: 100%; min-height: 0; overflow: hidden; gap: clamp(4px, 0.65dvh, 10px); padding: clamp(12px, 1.65dvh, 26px) clamp(14px, 1.5vw, 32px); border-radius: clamp(14px, 1.8dvh, 24px); }
  .tv-target-buyback-title { font-size: clamp(0.9rem, 1.65dvh, 1.35rem); }
  .tv-target-buyback-list { flex: 1; min-height: 0; justify-content: space-between; }
  .tv-target-buyback-row { padding-block: clamp(2px, 0.4dvh, 8px); }
  .tv-target-buyback-name { font-size: clamp(0.75rem, 1.45dvh, 1.15rem); line-height: 1.25; }
  .tv-target-buyback-value { font-size: clamp(0.78rem, 1.55dvh, 1.25rem); line-height: 1.25; }
  .tv-target-video { min-height: 0; height: 100%; border-radius: clamp(16px, 2.2dvh, 32px); }
  .tv-target-karat { height: 100%; min-height: 0; gap: clamp(6px, 1.05dvh, 16px); padding: clamp(12px, 1.65dvh, 26px) clamp(14px, 1.6vw, 36px); border-radius: clamp(14px, 1.8dvh, 24px); }
  .tv-target-karat-title { font-size: clamp(0.85rem, 1.65dvh, 1.3rem); }
  .tv-target-updated { height: clamp(22px, 2.6dvh, 32px); padding-inline: clamp(8px, 0.75vw, 14px); font-size: clamp(10px, 1.15dvh, 14px); }
  .tv-target-karat-cell { padding: clamp(3px, 0.45dvh, 7px) clamp(6px, 0.6vw, 10px); border-radius: clamp(8px, 1dvh, 12px); }
  .tv-target-karat-name { font-size: clamp(0.65rem, 1.25dvh, 0.95rem); line-height: 1.3; }
  .tv-target-karat-value { font-size: clamp(0.75rem, 1.6dvh, 1.25rem); line-height: 1.3; }
}`;

  // video helpers
  const YT_HOSTS = new Set(["youtube.com", "www.youtube.com", "m.youtube.com", "music.youtube.com", "youtube-nocookie.com", "www.youtube-nocookie.com", "youtu.be", "www.youtu.be"]);
  function getYouTubeVideoId(value) {
    if (!value) return null;
    try {
      const url = new URL(value);
      if (url.protocol !== "https:" || !YT_HOSTS.has(url.hostname.toLowerCase().replace(/\.$/, "")) || (url.port !== "" && url.port !== "443") || url.username || url.password) return null;
      const segments = url.pathname.split("/").filter(Boolean);
      let id = "";
      if (url.hostname === "youtu.be" || url.hostname === "www.youtu.be") id = segments[0] || "";
      else if (url.pathname.replace(/\/$/, "") === "/watch") id = url.searchParams.get("v") || "";
      else if (segments.length >= 2 && ["embed", "shorts", "live"].includes(segments[0])) id = segments[1];
      return /^[A-Za-z0-9_-]{11}$/.test(id) ? id : null;
    } catch { return null; }
  }
  function youtubeEmbedUrl(id, options = {}) {
    const { autoplay = false, controls = true, loop = false } = options;
    const params = new URLSearchParams({ autoplay: autoplay ? "1" : "0", controls: controls ? "1" : "0", playsinline: "1", rel: "0" });
    if (autoplay) params.set("mute", "1");
    if (loop) { params.set("loop", "1"); params.set("playlist", id); }
    return `https://www.youtube-nocookie.com/embed/${id}?${params.toString()}`;
  }
  function hasCacheStorage() { return "caches" in window; }
  function readCachedList() { try { const raw = localStorage.getItem(CACHED_KEY); if (!raw) return []; const p = JSON.parse(raw); return Array.isArray(p) ? p.filter((x) => typeof x === "string" && x.length > 0) : []; } catch { return []; } }
  function writeCachedList(urls) { try { localStorage.setItem(CACHED_KEY, JSON.stringify(urls)); } catch {} }
  async function getCachedVideoBlobUrl(sourceUrl) {
    if (!sourceUrl || !hasCacheStorage()) return null;
    try { const cache = await caches.open(CACHE_NAME); const match = await cache.match(sourceUrl); if (!match) return null; const blob = await match.blob(); if (!blob || blob.size <= 0) { await cache.delete(sourceUrl); return null; } return URL.createObjectURL(blob); } catch { return null; }
  }
  async function getLatestCachedVideo(excludeUrl, failedUrls) {
    const candidates = readCachedList().filter((item) => item !== excludeUrl && !(failedUrls && failedUrls.has(item)));
    for (const candidate of candidates) { const blobUrl = await getCachedVideoBlobUrl(candidate); if (blobUrl) return { sourceUrl: candidate, blobUrl }; }
    return null;
  }
  async function pruneOldCachedVideos(keepUrls) {
    if (!hasCacheStorage()) return;
    const keepSet = new Set(keepUrls.slice(0, 2));
    try {
      const cache = await caches.open(CACHE_NAME); const keys = await cache.keys();
      await Promise.all(keys.filter((request) => { const u = new URL(request.url, window.location.origin); return !keepSet.has(u.pathname + u.search) && !keepSet.has(request.url); }).map((request) => cache.delete(request)));
    } catch {}
  }
  async function downloadAndCacheVideo(sourceUrl, fetchUrl, signal) {
    const response = await fetch(fetchUrl, { signal, cache: "no-store" });
    if (!response.ok) throw new Error(`HTTP ${response.status}`);
    const contentType = (response.headers.get("content-type") || "").split(";")[0].trim().toLowerCase();
    if (contentType && !contentType.startsWith("video/") && contentType !== "application/octet-stream") throw new Error(`Tipe konten bukan video (${contentType})`);
    const blob = await response.blob();
    if (!blob || blob.size <= 0) throw new Error("File video kosong");
    if (hasCacheStorage()) { try { const cache = await caches.open(CACHE_NAME); await cache.put(sourceUrl, new Response(blob, { status: 200, headers: { "Content-Type": blob.type || contentType || "video/mp4" } })); } catch {} }
    const nextList = [sourceUrl, ...readCachedList().filter((item) => item !== sourceUrl)].slice(0, 2);
    writeCachedList(nextList); await pruneOldCachedVideos(nextList);
    return URL.createObjectURL(blob);
  }

  // chart
  function formatRupiah(value) { return Number(value).toLocaleString("id-ID"); }
  function formatDayLabel(isoDate, isLast) {
    if (isLast) return "Hari ini";
    const parsed = new Date(`${isoDate}T00:00:00+07:00`);
    if (Number.isNaN(parsed.getTime())) return isoDate;
    return `${parsed.getDate()} ${SHORT_MONTHS[parsed.getMonth()]}`;
  }
  function buildSevenDayPoints(history) {
    const sorted = [...history].sort((a, b) => a.date.localeCompare(b.date));
    const byDate = new Map(sorted.map((pt) => [pt.date, pt]));
    const anchorIso = sorted.length ? sorted[sorted.length - 1].date : null;
    const anchorDate = anchorIso ? new Date(`${anchorIso}T00:00:00+07:00`) : new Date();
    if (Number.isNaN(anchorDate.getTime())) return sorted.slice(-7);
    const dates = [];
    for (let offset = -6; offset <= 0; offset++) {
      const d = new Date(anchorDate.getTime() + offset * 86400000);
      dates.push(`${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`);
    }
    let carry = sorted[0];
    return dates.map((date) => { const found = byDate.get(date); if (found) { carry = found; return found; } return { date, jual: carry.jual, beli: carry.beli }; });
  }
  function computeChange(values) {
    if (values.length < 2) return { show: false, up: true, text: "", color: "#525252" };
    const latest = values[values.length - 1], prev = values[values.length - 2], diff = latest - prev;
    if (diff === 0) return { show: false, up: true, text: "", color: "#525252" };
    const pct = prev > 0 ? ((Math.abs(diff) / prev) * 100).toFixed(2).replace(".", ",") : "0,00";
    const up = diff > 0;
    return { show: true, up, text: `${up ? "Naik" : "Turun"} Rp${formatRupiah(Math.abs(diff))} (${pct}%)`, color: up ? "#15803d" : "#b91c1c" };
  }
  function chartHtml(history, active) {
    if (!history || !history.length) return `<div class="tv-v1-glass flex h-full w-full items-center justify-center rounded-[1.5rem] border border-white/90 px-6 text-center text-sm font-semibold text-[#525252]">Grafik harga LM Raja Emas Indonesia belum tersedia.</div>`;
    const rawPoints = history.slice(-7);
    const points = buildSevenDayPoints(rawPoints);
    const jualSeries = points.map((p) => p.jual), beliSeries = points.map((p) => p.beli);
    const jualToday = jualSeries[jualSeries.length - 1], beliToday = beliSeries[beliSeries.length - 1];
    const jualChange = computeChange(rawPoints.map((p) => p.jual)), beliChange = computeChange(rawPoints.map((p) => p.beli));
    const allValues = [...jualSeries, ...beliSeries];
    const rawMin = Math.min(...allValues), rawMax = Math.max(...allValues);
    const step = rawMax - rawMin <= 150000 ? 25000 : 50000, minSpan = step * 4;
    let yMin = Math.floor((rawMin - step * 0.4) / step) * step, yMax = Math.ceil((rawMax + step * 0.4) / step) * step;
    if (yMax - yMin < minSpan) { const mid = Math.round(((yMin + yMax) / 2) / step) * step; yMin = mid - minSpan / 2; yMax = mid + minSpan / 2; }
    const span = Math.max(1, yMax - yMin);
    const yOf = (val) => +(300 - ((val - yMin) / span) * 284).toFixed(1);
    const xOf = (idx) => points.length === 1 ? 716 : +(84 + (idx * 632) / (points.length - 1)).toFixed(1);
    const buildPath = (arr) => arr.map((v, i) => `${i === 0 ? "M" : "L"}${xOf(i)} ${yOf(v)}`).join(" ");
    const yTicks = [0, 0.25, 0.5, 0.75, 1].map((ratio) => ({ y: +(16 + ratio * 284).toFixed(1), label: formatRupiah(Math.round(yMax - ratio * span)) }));
    const upSvg = `<svg class="shrink-0" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M3 17l6 -6l4 4l8 -8"></path><path d="M14 7l7 0l0 7"></path></svg>`;
    const downSvg = `<svg class="shrink-0" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M3 7l6 6l4 -4l8 8"></path><path d="M21 10l0 7l-7 0"></path></svg>`;
    const changeEl = (chg) => chg.show ? `<p class="flex items-center gap-1 whitespace-nowrap text-[11px] font-medium sm:text-xs" style="color: ${chg.color}">${chg.up ? upSvg : downSvg}<span>${esc(chg.text)}</span><span class="font-normal text-[#525252]">dari kemarin</span></p>` : "";
    return `<section aria-label="Grafik harga LM Raja Emas Indonesia" class="tv-v1-glass flex h-full w-full flex-col gap-3 rounded-[1.5rem] px-5 py-4 text-[#0f052c] sm:rounded-[2rem] sm:px-8 sm:py-6"><div class="flex flex-wrap items-center justify-between gap-3"><h2 class="text-base font-bold leading-6 sm:text-xl">Grafik LM Raja Emas Indonesia <span class="text-xs font-normal text-[#737373]">(per gram)</span></h2><p class="text-xs font-normal text-[#525252] sm:text-sm">7 hari terakhir</p></div><div class="flex min-h-0 flex-1 flex-col gap-4 lg:flex-row lg:gap-8"><div class="flex shrink-0 flex-col justify-center gap-3.5 lg:w-[260px]"><div class="flex flex-col gap-1"><p class="flex items-center gap-2.5 text-xs font-normal text-[#525252] sm:text-base"><span aria-hidden="true" class="h-1 w-5 rounded-full bg-[#371f76]"></span>Harga LM 24K 1g hari ini</p><p class="text-2xl font-medium tracking-tight text-[#371f76] tabular-nums sm:text-[2.25rem] sm:leading-[1.2]">Rp${formatRupiah(jualToday)}</p>${changeEl(jualChange)}</div><div role="presentation" class="h-px bg-[#eceafe]"></div><div class="flex flex-col gap-1"><p class="flex items-center gap-2.5 text-xs font-normal text-[#525252] sm:text-base"><span aria-hidden="true" class="h-1 w-5 rounded-full bg-[#b78e1a]"></span>Harga buyback hari ini</p><p class="text-2xl font-medium tracking-tight text-[#0f052c] tabular-nums sm:text-[2.25rem] sm:leading-[1.2]">Rp${formatRupiah(beliToday)}</p>${changeEl(beliChange)}</div></div><div class="flex min-h-0 min-w-0 flex-1 items-center justify-center"><svg role="img" aria-label="Grafik harga LM Raja Emas Indonesia" viewBox="0 0 740 340" class="h-full max-h-full w-full overflow-visible tabular-nums"><g stroke="#eceafe" stroke-width="1">${yTicks.map((tick) => `<line x1="84" y1="${tick.y}" x2="716" y2="${tick.y}"></line>`).join("")}</g><g fill="#525252" font-size="14" text-anchor="end">${yTicks.map((tick) => `<text x="72" y="${tick.y + 4}">${tick.label}</text>`).join("")}</g><line x1="716" y1="16" x2="716" y2="300" stroke="#b3abf2" stroke-width="1.5" stroke-dasharray="4 5"></line>${points.length > 1 ? `<path class="${active ? "tv-chart-draw" : ""}" d="${buildPath(beliSeries)}" fill="none" stroke="#b78e1a" stroke-width="3" stroke-linecap="round" stroke-linejoin="round" pathLength="1000"></path><path class="${active ? "tv-chart-draw" : ""}" d="${buildPath(jualSeries)}" fill="none" stroke="#371f76" stroke-width="3" stroke-linecap="round" stroke-linejoin="round" pathLength="1000"></path>` : ""}${points.slice(0, -1).map((pt, idx) => `<g><circle cx="${xOf(idx)}" cy="${yOf(pt.beli)}" r="3.5" fill="#b78e1a" stroke="#fff" stroke-width="1.5"></circle><circle cx="${xOf(idx)}" cy="${yOf(pt.jual)}" r="3.5" fill="#371f76" stroke="#fff" stroke-width="1.5"></circle></g>`).join("")}<circle cx="716" cy="${yOf(beliToday)}" r="7" fill="#b78e1a" stroke="#fff" stroke-width="3"></circle><circle cx="716" cy="${yOf(jualToday)}" r="7" fill="#371f76" stroke="#fff" stroke-width="3"></circle><g font-size="15" text-anchor="middle">${points.map((pt, idx) => { const isLast = idx === points.length - 1; return `<text x="${xOf(idx)}" y="330" fill="${isLast ? "#371f76" : "#525252"}" font-weight="${isLast ? "500" : "400"}">${esc(formatDayLabel(pt.date, isLast))}</text>`; }).join("")}</g></svg></div></div></section>`;
  }

  R.mountBranchDeviceGate({
    label: "TV Display",
    onReady({ branchCode, app }) {
      const state = {
        display: null, loading: true, error: null, lastUpdated: null, muted: false, fullscreen: false,
        announcement: "", speechError: null, failedVideoUrl: null, rightPanelMode: "video",
        callFlash: null, videoClientId: (window.crypto && crypto.randomUUID) ? crypto.randomUUID() : String(Date.now()),
        videoTurnGranted: false, videoTurnPosition: 0, videoTurnStatus: "checking", videoTurnExpired: false,
        resolvedVideo: null, initialized: false, serverOffset: 0,
      };
      const previousCalls = new Set();
      let nowDate = null, clockTimer = null, refreshTimer = null, callFlashTimer = null, speakTimer = null, modeTimer = null, videoTurnCleanup = null, videoTurnKey = "";
      let idleExpiredTimer = null;
      let bannerKey = "";
      const speechQueue = [], audioState = { speaking: false, audio: null, ctx: null };

      app.innerHTML = `<main class="tv-target-root relative flex min-h-dvh flex-col overflow-x-hidden overflow-y-auto bg-[#f6f6ff] text-[#0f052c] tabular-nums md:h-dvh md:overflow-hidden" data-tv-root="">${kioskBackground()}<style>${tvStyles}</style><a href="#tv-content" class="skip-link">Lewati ke informasi antrian</a><header class="tv-target-header tv-v1-navbar relative z-10 min-h-[76px] shrink-0 py-3"><div class="tv-target-header-inner mx-auto flex h-full w-full max-w-[1920px] items-center justify-between gap-2 px-4 sm:px-6 lg:px-10"><div class="tv-target-brand inline-flex min-w-0 items-center gap-2.5"><img src="/logo-rei-2.webp?v=985a0628" alt="Logo Raja Emas Indonesia" width="32" height="32" sizes="32px" class="tv-target-brand-mark h-8 w-8 shrink-0 object-contain"><span class="tv-target-brand-name whitespace-nowrap text-sm font-bold uppercase tracking-[0.01em] text-[#966e0e] sm:text-base" style="font-family: var(--font-open-sans), 'Open Sans', sans-serif">Raja Emas Indonesia</span></div><div class="tv-target-header-tools flex flex-wrap items-center justify-end gap-2.5 sm:gap-3.5"><span data-tv-fs=""></span><p class="tv-target-clock flex items-baseline gap-2.5 text-xs text-[#525252] sm:gap-3 sm:text-sm"><span data-tv-date="">Memuat tanggal</span><span class="tv-target-time text-xl font-medium tracking-tight text-[#0f052c] tabular-nums sm:text-2xl" data-tv-time="">--.--</span></p></div></div></header><div id="tv-content" class="tv-target-content relative z-10 mx-auto flex w-full max-w-[1920px] flex-1 flex-col gap-2.5 px-4 py-2.5 sm:px-6 md:min-h-0 md:px-6 md:py-3 lg:px-10" data-tv-content=""></div><div class="sr-only" aria-live="assertive" aria-atomic="true" data-tv-announce=""></div></main>`;
      const root = app.querySelector("[data-tv-root]");
      const contentEl = app.querySelector("[data-tv-content]");
      const dateEl = app.querySelector("[data-tv-date]");
      const timeEl = app.querySelector("[data-tv-time]");
      const fsEl = app.querySelector("[data-tv-fs]");
      const announceEl = app.querySelector("[data-tv-announce]");
      const $ = (sel) => root.querySelector(sel);

      function callSig(call) { return `${call.id}:${call.call_count}`; }
      function callTime(c) { return new Date(c.called_at || 0).getTime(); }
      function escAttr(v) { return esc(v).replace(/"/g, "&quot;"); }

      function renderFs() {
        fsEl.innerHTML = !state.fullscreen ? `<button type="button" data-tv-expand="" class="inline-flex h-8 w-8 items-center justify-center rounded-full border border-[#d4d4d4] bg-white/70 text-[#525252] transition hover:bg-white" aria-label="Tampilkan layar penuh" title="Layar penuh">${R.icon("expand")}</button>` : "";
      }
      function renderClock() {
        if (!nowDate) { dateEl.textContent = "Memuat tanggal"; timeEl.textContent = "--.--"; return; }
        dateEl.textContent = R.formatDate(nowDate.toISOString(), { weekday: "long", day: "numeric", month: "long", year: "numeric" });
        timeEl.textContent = R.formatClock(nowDate).slice(0, 5).replace(":", ".");
      }

      function displayData() { return state.display; }
      function activeBottomTab() {
        const d = displayData();
        const hasLm = Boolean(d && d.lm_rei_prices && d.lm_rei_prices.items && d.lm_rei_prices.items.length);
        return state.rightPanelMode === "chart" && hasLm ? "lm_rei" : "karat";
      }
      function videoUrl() { const d = displayData(); return (d && d.tv_video && d.tv_video.url) || ""; }
      function videoErrorMsg() { return state.failedVideoUrl === videoUrl() ? "Video tidak dapat diputar. Periksa file video di Superadmin." : null; }
      function hasVideo() { const d = displayData(); const u = videoUrl(); return Boolean(d && d.tv_video && d.tv_video.enabled && u); }
      function hasChartHistory() { const d = displayData(); return Boolean(d && d.gold_price_history && d.gold_price_history.length); }
      function hasLmReiPrices() { const d = displayData(); return Boolean(d && d.lm_rei_prices && d.lm_rei_prices.items && d.lm_rei_prices.items.length); }
      function canShowSecondPhase() { return hasChartHistory() || hasLmReiPrices(); }
      function showChartSlide() { return state.rightPanelMode === "chart" && hasChartHistory(); }
      function shouldRequestVideoTurn() { return Boolean(hasVideo() && !videoErrorMsg() && state.rightPanelMode === "video" && state.videoClientId && !state.videoTurnExpired); }
      function canPlayVideo() { return shouldRequestVideoTurn() && state.videoTurnGranted; }

      function formatRpPrice(value, raw) {
        const d = displayData();
        const currency = new Intl.NumberFormat("id-ID", { style: "currency", currency: (d && d.gold_prices && d.gold_prices.mata_uang) || "IDR", maximumFractionDigits: 0 });
        const base = value || currency.format(raw);
        return base.replace(/^Rp\s+/i, "Rp");
      }
      function formatLmReiLabel(item) {
        const formattedWeight = Number(item.weight_grams).toLocaleString("id-ID", { maximumFractionDigits: 2 });
        return item.code === "LMK-20" ? `Kitkat Gold ${formattedWeight} gr` : `${formattedWeight} gr`;
      }

      function renderBanners() {
        const key = `${state.error ? "e" : ""}|${state.speechError || ""}`;
        if (key === bannerKey) return;
        bannerKey = key;
        let html = "";
        if (state.error) html += `<div class="shrink-0 rounded-xl border border-amber-300/70 bg-amber-50 px-4 py-1.5 text-xs font-bold text-amber-800" role="status">Menampilkan data terakhir. ${esc(R.errorMessage(state.error))}</div>`;
        if (state.speechError) html += `<div class="shrink-0 rounded-xl border border-amber-300/70 bg-amber-50 px-4 py-1.5 text-xs font-bold text-amber-800" role="status">${esc(state.speechError)}</div>`;
        const el = $("[data-tv-banners]");
        if (el) el.innerHTML = html;
      }

      function buildLayout() {
        const d = displayData();
        const branchText = ((d && d.branch && d.branch.name) || branchCode).replace(/^raja\s+emas(?:\s+indonesia)?\s*[-–—]\s*/i, "").replace(/\s*-\s*/g, " \u2013 ");
        contentEl.innerHTML = `<div class="flex flex-col gap-2.5 md:min-h-0 md:flex-1" data-tv-shell=""><div data-tv-banners="" class="flex flex-col gap-2.5"></div><div class="tv-target-title-row shrink-0 flex flex-wrap items-center justify-between gap-2"><div><h1 class="text-xl font-bold tracking-tight text-[#371f76] sm:text-2xl">Selamat datang di Raja Emas Indonesia</h1><p class="mt-1 flex items-center gap-1.5 text-xs leading-none text-[#525252] sm:text-sm"><svg class="h-[1.15em] w-[1.15em] shrink-0 text-[#525252]" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 21s-6-5.686-6-10a6 6 0 1 1 12 0c0 4.314-6 10-6 10z"></path><circle cx="12" cy="11" r="2.5"></circle></svg><span class="leading-none">${esc(branchText)}</span></p></div></div><div class="tv-target-grid grid flex-1 gap-4 md:min-h-0 md:grid-cols-[minmax(220px,0.47fr)_minmax(0,1fr)] lg:grid-cols-[minmax(330px,430px)_minmax(0,1fr)]"><div class="tv-target-left flex flex-col gap-3.5 md:min-h-0"><div data-tv-queue=""></div><div data-tv-buyback=""></div></div><div class="tv-target-right flex min-w-0 flex-col gap-3.5 md:min-h-0"><div data-tv-video-slot=""></div><div data-tv-karat-slot=""></div></div></div></div>`;
        bannerKey = "__reset__";
        renderBanners();
      }

      function renderQueue() {
        const el = $("[data-tv-queue]");
        if (!el) return;
        const d = displayData();
        const calls = [...((d && d.called) || [])].sort((a, b) => callTime(b) - callTime(a));
        const serving = (d && d.serving) || [];
        const activeCall = calls[0] || serving[0] || null;
        const recentCalls = calls.filter((c) => !activeCall || c.id !== activeCall.id).slice(0, 3);
        const nextTickets = ((d && d.next) || []).slice(0, 5);
        const flash = state.callFlash;
        let mainHtml;
        if (activeCall) {
          mainHtml = `<p class="${flash ? "tv-v1-call" : ""} tv-target-ticket-code text-6xl font-semibold leading-none tracking-[-0.03em] text-[#371f76] tabular-nums sm:text-[5.5rem] xl:text-[6.75rem]">${esc(activeCall.ticket_code)}</p><p class="${flash ? "tv-v1-call" : ""} tv-target-counter mt-1 inline-flex items-center gap-3 text-xl font-bold text-[#724f10] sm:text-2xl"><span aria-hidden="true" class="tv-target-counter-rule h-[3px] w-7 rounded-full bg-[#724f10]"></span><span>${esc(activeCall.counter_name || "Counter")}</span><span aria-hidden="true" class="tv-target-counter-rule h-[3px] w-7 rounded-full bg-[#724f10]"></span></p>`;
        } else {
          mainHtml = `<p class="tv-target-ticket-code text-6xl font-semibold leading-none tracking-[-0.03em] text-[#d7d4fc] tabular-nums sm:text-[5.5rem] xl:text-[6.75rem]">---</p><p class="tv-target-empty-call mt-1 text-sm font-medium text-[#737373] sm:text-base">Belum ada nomor yang dipanggil</p>`;
        }
        el.innerHTML = `<section aria-label="Antrian" aria-live="polite" class="tv-target-queue tv-v1-glass relative flex flex-1 flex-col justify-between gap-4 overflow-hidden rounded-[2rem] px-5 py-5 sm:px-8 sm:py-6${flash ? " tv-v1-ring border-[#b78e1a]" : ""}"><div class="tv-target-queue-main flex flex-1 flex-col items-center justify-center gap-1.5 text-center"><span class="tv-target-ticket-label text-xs font-normal tracking-normal text-[#525252] sm:text-base">Nomor antrian</span>${mainHtml}</div><div class="tv-target-queue-list flex flex-col gap-4 border-t border-[#eceafe] pt-5 pb-1"><div class="tv-target-queue-next flex flex-col gap-2"><div class="flex flex-wrap items-center gap-2.5"><h2 class="tv-target-section-title text-xs font-normal text-[#525252] sm:text-sm">Antrian berikutnya</h2><span class="tv-target-waiting-badge inline-flex h-7 items-center whitespace-nowrap rounded-full border border-[#d7d4fc] bg-[#eceafe] px-3 text-xs font-medium text-[#371f76] sm:text-sm">${(d && d.next ? d.next.length : 0)} antrian menunggu</span></div>${nextTickets.length ? `<ul class="tv-target-ticket-list flex flex-wrap items-center gap-6 sm:gap-8">${nextTickets.map((item, idx) => `<li><span class="tv-target-queue-code whitespace-nowrap text-xl font-medium text-[#0f052c] tabular-nums sm:text-2xl">${esc(item.ticket_code)}</span></li>`).join("")}</ul>` : `<p class="tv-target-queue-code text-xl font-medium text-[#0f052c] sm:text-2xl">-</p>`}</div><div role="presentation" class="h-px bg-[#eceafe]"></div><div class="tv-target-queue-recent flex flex-col gap-2"><h2 class="tv-target-section-title text-xs font-normal text-[#525252] sm:text-sm">Panggilan terakhir</h2>${recentCalls.length ? `<ul class="tv-target-ticket-list flex flex-wrap items-center gap-6 sm:gap-8">${recentCalls.map((item) => `<li><span class="tv-target-queue-code whitespace-nowrap text-xl font-medium text-[#0f052c] tabular-nums sm:text-2xl">${esc(item.ticket_code)}</span></li>`).join("")}</ul>` : `<p class="tv-target-queue-code text-xl font-medium text-[#0f052c] sm:text-2xl">-</p>`}</div></div></section>`;
      }

      function renderBuyback() {
        const el = $("[data-tv-buyback]");
        if (!el) return;
        const d = displayData();
        const goldTables = d && d.gold_prices ? Object.entries(d.gold_prices.tabel) : [];
        const buybackEntry = goldTables.find(([, t]) => t.kolom.includes("kadar")) || goldTables[1];
        const buybackItems = (buybackEntry && buybackEntry[1].wilayah[0] && buybackEntry[1].wilayah[0].harga ? buybackEntry[1].wilayah[0].harga : []).slice(0, 6);
        el.innerHTML = `<section aria-label="Harga beli per gram" class="tv-target-buyback tv-v1-glass flex shrink-0 flex-col gap-2 rounded-[1.5rem] px-5 py-4 sm:px-7 sm:py-5 md:min-h-0"><div class="flex shrink-0 items-baseline justify-between gap-2"><h2 class="tv-target-buyback-title text-base font-bold text-[#0f052c] sm:text-lg">Harga beli <span class="text-xs font-normal text-[#737373]">(per gram)</span></h2></div>${buybackItems.length ? `<ul class="tv-target-buyback-list flex flex-col divide-y divide-[#eceafe]">${buybackItems.map((row, idx) => `<li class="tv-target-buyback-row flex items-baseline justify-between gap-3 py-1.5"><span class="tv-target-buyback-name truncate text-sm font-normal text-[#525252] sm:text-base" title="${escAttr(row.produk)}">${esc(R.formatGoldProductName(row.produk))}</span><span class="tv-target-buyback-value shrink-0 text-sm font-medium text-[#0f052c] tabular-nums sm:text-lg">${esc(formatRpPrice(row.harga_format, row.harga))}</span></li>`).join("")}</ul>` : `<p class="my-auto text-center text-sm font-semibold text-[#737373]">Data harga jual belum tersedia.</p>`}</section>`;
      }

      function renderVideoSlot(force) {
        const el = $("[data-tv-video-slot]");
        if (!el) return;
        const d = displayData();
        const showChart = showChartSlide();
        const url = videoUrl();
        const ytId = getYouTubeVideoId(url);
        const verr = videoErrorMsg();
        const sig = [url, showChart, verr || "", ytId || "", canPlayVideo() ? "1" : "0", state.videoTurnStatus, state.resolvedVideo ? `${state.resolvedVideo.sourceUrl}|${state.resolvedVideo.blobUrl}` : "", Boolean(d && hasVideo()), state.rightPanelMode].join("~");
        if (!force && el.getAttribute("data-sig") === sig) return;
        el.setAttribute("data-sig", sig);
        let videoContent;
        if (d && hasVideo()) {
          if (verr) videoContent = `<div class="flex h-full w-full items-center justify-center px-6 text-center text-sm font-bold text-amber-200" role="status">${esc(verr)}</div>`;
          else if (ytId) {
            if (!canPlayVideo()) videoContent = `<div class="flex h-full w-full items-center justify-center px-6 text-center text-sm font-semibold text-[#eceafe]" role="status">${state.videoTurnStatus === "unavailable" ? "Pengatur giliran video tidak tersedia. Video dijeda." : "Memeriksa giliran video..."}</div>`;
            else if (showChart) videoContent = "";
            else videoContent = `<iframe src="${escAttr(youtubeEmbedUrl(ytId, { autoplay: true, controls: false, loop: true }))}" title="${escAttr((d.tv_video && d.tv_video.title) || "Video perusahaan")}" allow="autoplay; encrypted-media; picture-in-picture" referrerpolicy="strict-origin-when-cross-origin" class="h-full w-full border-0 bg-[#120729]"></iframe>`;
          } else if (!state.resolvedVideo) {
            videoContent = `<div class="flex h-full w-full items-center justify-center bg-[#120729]" role="status" aria-label="Memuat video"><svg class="h-12 w-12 animate-spin text-[#eceafe]" viewBox="0 0 24 24" fill="none" aria-hidden="true"><circle class="opacity-25" cx="12" cy="12" r="10" stroke="currentColor" stroke-width="3"></circle><path class="opacity-90" fill="currentColor" d="M4 12a8 8 0 0 1 8-8v3a5 5 0 0 0-5 5H4z"></path></svg></div>`;
          } else {
            videoContent = `<video data-tv-video="" src="${escAttr(state.resolvedVideo.blobUrl)}" autoplay="" muted="" playsinline="" preload="auto" class="h-full w-full bg-[#120729] object-cover"></video>`;
          }
        } else {
          videoContent = `<div class="tv-target-video-empty flex h-full w-full flex-col items-center justify-center gap-3.5 bg-[rgba(39,19,88,0.9)] px-6 text-center text-[#eceafe]"><span class="tv-target-play-icon flex h-[72px] w-[72px] items-center justify-center rounded-full border border-white/30 bg-white/[0.16] text-white">${R.icon("play", "", "lg")}</span><span class="tv-target-video-title text-base font-normal text-[#eceafe]">Video perusahaan</span></div>`;
        }
        el.innerHTML = `<section aria-label="${showChart ? "Grafik harga LM Raja Emas Indonesia" : "Video perusahaan"}" class="tv-target-video relative flex aspect-video min-h-[200px] flex-1 overflow-hidden rounded-[2rem] md:aspect-auto md:min-h-0${showChart ? " tv-v1-swap" : ""}"><div class="flex h-full w-[200%] shrink-0 transition-transform duration-[900ms] ease-[cubic-bezier(0.65,0,0.35,1)] ${showChart ? "-translate-x-1/2" : "translate-x-0"}"><div class="h-full w-1/2 shrink-0 overflow-hidden rounded-[2rem] bg-[rgba(39,19,88,0.9)] text-[#eceafe]">${videoContent}</div><div class="h-full w-1/2 shrink-0 overflow-hidden rounded-[2rem]">${chartHtml((d && d.gold_price_history) || [], showChart)}</div></div></section>`;
        const video = el.querySelector("[data-tv-video]");
        if (video) {
          video.addEventListener("canplay", () => { video.muted = true; if (!showChartSlide() && video.paused) void video.play().catch(() => {}); });
          video.addEventListener("error", async () => {
            const failedUrl = state.resolvedVideo ? state.resolvedVideo.sourceUrl : url;
            const fallback = await getLatestCachedVideo(failedUrl);
            if (fallback && fallback.sourceUrl !== failedUrl) { state.resolvedVideo = fallback; renderVideoSlot(true); return; }
            if (fallback) { state.resolvedVideo = fallback; renderVideoSlot(true); return; }
            state.failedVideoUrl = failedUrl; state.resolvedVideo = null; renderVideoSlot(true);
          });
          video.addEventListener("ended", () => {
            if (canShowSecondPhase()) { setRightPanelMode("chart"); return; }
            video.currentTime = 0; void video.play().catch(() => {});
          });
        }
        syncVideoElementPlayback();
      }

      function syncVideoElementPlayback() {
        const video = $("[data-tv-video]");
        if (!video) return;
        video.muted = true; video.defaultMuted = true;
        if (showChartSlide()) video.pause();
        else if (state.rightPanelMode === "video") { video.currentTime = 0; void video.play().catch(() => {}); }
      }

      function renderKarat() {
        const el = $("[data-tv-karat-slot]");
        if (!el) return;
        const d = displayData();
        const tab = activeBottomTab();
        const hasLm = hasLmReiPrices();
        const goldTables = d && d.gold_prices ? Object.entries(d.gold_prices.tabel) : [];
        const karatEntry = goldTables.find(([, t]) => !t.kolom.includes("kadar")) || goldTables[0];
        const karatItems = (karatEntry && karatEntry[1].wilayah[0] && karatEntry[1].wilayah[0].harga) || [];
        const karatRows = [];
        for (let i = 0; i < karatItems.length; i += 7) karatRows.push(karatItems.slice(i, i + 7));
        const lmItems = (d && d.lm_rei_prices && d.lm_rei_prices.items) || [];
        const lmRows = [];
        for (let i = 0; i < lmItems.length; i += 5) lmRows.push(lmItems.slice(i, i + 5));
        const updatedRaw = tab === "lm_rei" ? (d && d.lm_rei_prices && d.lm_rei_prices.updated_at) : (d && d.gold_prices && d.gold_prices.diperbarui);
        const updated = updatedRaw ? R.formatTime(updatedRaw).replace(":", ".") : "";
        let body;
        if (tab === "lm_rei") {
          body = `<div class="tv-target-karat-rows flex flex-1 flex-col justify-between">${lmRows.map((rowGroup, rowIdx) => `<div class="tv-target-karat-row tv-row-in flex flex-col" style="animation-delay: ${(rowIdx * 0.09 + 0.15).toFixed(2)}s">${rowIdx > 0 ? `<div role="presentation" aria-hidden="true" class="my-1 h-px bg-[#eceafe]"></div>` : ""}<div class="grid grid-cols-2 gap-x-4 gap-y-1.5 sm:grid-cols-3 md:grid-cols-5 md:gap-x-6">${rowGroup.map((item) => { const isKitkat = item.code === "LMK-20"; return `<div class="tv-target-karat-cell flex min-w-0 flex-col justify-center rounded-xl px-2.5 py-1 ${isKitkat ? "border border-[#ead48e] bg-[rgba(246,239,217,0.85)]" : "border border-transparent"}"><span class="tv-target-karat-name truncate text-xs sm:text-[0.9375rem] ${isKitkat ? "font-semibold text-[#724f10]" : "font-normal text-[#525252]"}">${esc(formatLmReiLabel(item))}</span><span class="tv-target-karat-value whitespace-nowrap text-sm font-medium text-[#0f052c] tabular-nums sm:text-xl">${esc(formatRpPrice(item.price_format, item.price))}</span></div>`; }).join("")}</div></div>`).join("")}</div>`;
        } else if (karatRows.length) {
          body = `<div class="tv-target-karat-rows flex flex-1 flex-col justify-between">${karatRows.map((rowGroup, rowIdx) => `<div class="tv-target-karat-row tv-row-in flex flex-col" style="animation-delay: ${(rowIdx * 0.09 + 0.15).toFixed(2)}s">${rowIdx > 0 ? `<div role="presentation" aria-hidden="true" class="my-1 h-px bg-[#eceafe]"></div>` : ""}<div class="tv-target-karat-items grid grid-cols-3 gap-x-3 gap-y-1.5 sm:grid-cols-4 md:grid-cols-7 md:gap-x-4">${rowGroup.map((row, idx) => { const isFirst = rowIdx === 0 && idx === 0; return `<div class="tv-target-karat-cell flex min-w-0 flex-col justify-center rounded-xl px-2.5 py-1 ${isFirst ? "border border-[#ead48e] bg-[rgba(246,239,217,0.85)]" : "border border-transparent"}"><span class="tv-target-karat-name truncate text-xs sm:text-[0.9375rem] ${isFirst ? "font-semibold text-[#724f10]" : "font-normal text-[#525252]"}" title="${escAttr(R.formatGoldProductName(row.produk))}">${esc(R.formatGoldProductName(row.produk))}</span><span class="tv-target-karat-value whitespace-nowrap text-sm font-medium text-[#0f052c] tabular-nums sm:text-xl">${esc(formatRpPrice(row.harga_format, row.harga))}</span></div>`; }).join("")}</div></div>`).join("")}</div>`;
        } else {
          body = `<p class="py-3 text-center text-sm font-semibold text-[#737373]">Data harga emas per karat belum tersedia.</p>`;
        }
        const tabSpan = (label, active) => `<li class="relative pb-2"><span class="tv-target-karat-title text-base font-bold transition-colors duration-300 sm:text-xl ${active ? "text-[#0f052c]" : "text-[#737373]"}">${label}</span><span aria-hidden="true" class="absolute bottom-0 left-0 right-0 h-[2px] origin-left rounded-full bg-[#371f76] transition-transform duration-500 ${active ? "scale-x-100" : "scale-x-0"}"></span></li>`;
        el.innerHTML = `<section aria-label="Informasi harga" class="tv-target-karat tv-v1-glass flex shrink-0 flex-col gap-3 rounded-[1.5rem] px-5 py-4 sm:px-8 sm:py-5${tab === "lm_rei" ? " tv-v1-swap" : ""}"><div class="tv-target-karat-header flex flex-wrap items-center justify-between gap-2"><ul class="flex items-center gap-8" aria-label="Kategori harga">${tabSpan("Harga emas per karat", tab === "karat")}${hasLm ? tabSpan("Harga LM Raja Emas", tab === "lm_rei") : ""}</ul>${updated ? `<span class="tv-target-updated inline-flex h-8 items-center gap-1.5 rounded-full border border-[#ead48e] bg-[rgba(246,239,217,0.85)] px-3 text-xs font-medium text-[#4a2f0c] sm:text-sm">${R.icon("refresh", "text-[#4a2f0c]")}Diperbarui ${esc(updated)}</span>` : ""}</div>${body}</section>`;
      }

      function renderAll(forceVideo) {
        if (!state.display) return;
        if (!contentEl.querySelector("[data-tv-shell]")) buildLayout();
        renderBanners(); renderQueue(); renderBuyback(); renderVideoSlot(forceVideo); renderKarat();
        announceEl.textContent = state.announcement;
      }

      // ---- audio ----
      function unlockAudio() {
        try {
          const AudioCtx = window.AudioContext || window.webkitAudioContext;
          if (AudioCtx) { if (!audioState.ctx) audioState.ctx = new AudioCtx(); if (audioState.ctx.state === "suspended") void audioState.ctx.resume(); }
        } catch {}
      }
      async function playCallChime() {
        const AudioCtx = window.AudioContext || window.webkitAudioContext;
        if (!AudioCtx) return;
        if (!audioState.ctx) audioState.ctx = new AudioCtx();
        const ctx = audioState.ctx;
        if (ctx.state === "suspended") await ctx.resume();
        if (ctx.state !== "running") return;
        const nowTime = ctx.currentTime;
        const notes = [{ freq: 587.33, start: 0, duration: 0.22 }, { freq: 880, start: 0.18, duration: 0.36 }];
        notes.forEach(({ freq, start, duration }) => {
          const osc = ctx.createOscillator(), gain = ctx.createGain();
          osc.type = "sine"; osc.frequency.setValueAtTime(freq, nowTime + start);
          gain.gain.setValueAtTime(0.001, nowTime + start);
          gain.gain.exponentialRampToValueAtTime(0.18, nowTime + start + 0.02);
          gain.gain.exponentialRampToValueAtTime(0.001, nowTime + start + duration);
          osc.connect(gain); gain.connect(ctx.destination);
          osc.start(nowTime + start); osc.stop(nowTime + start + duration + 0.02);
        });
      }
      function playNextQueuedCall() {
        if (state.muted || audioState.speaking) return;
        const nextCall = speechQueue.shift();
        if (!nextCall) return;
        audioState.speaking = true;
        state.speechError = null; renderBanners();
        void playCallChime().catch(() => { state.speechError = "Nada panggilan awal tidak dapat diputar."; renderBanners(); });
        const spokenCode = nextCall.ticket_code.replace(/-/g, " ").split("").filter((ch) => ch.trim().length > 0).join(", ");
        const text = `Nomor antrean ${spokenCode}, layanan ${nextCall.service_name}, silakan menuju ${nextCall.counter_name}.`;
        state.announcement = text; announceEl.textContent = text;
        const audio = new Audio(R.api.displayTtsUrl(text));
        audio.preload = "auto"; audio.load(); audioState.audio = audio;
        if (speakTimer) clearTimeout(speakTimer);
        speakTimer = setTimeout(() => {
          if (state.muted) { audio.pause(); audio.src = ""; if (audioState.audio === audio) audioState.audio = null; speechQueue.length = 0; audioState.speaking = false; return; }
          let finished = false;
          const finishCurrent = () => { if (finished) return; finished = true; if (audioState.audio === audio) audioState.audio = null; audioState.speaking = false; playNextQueuedCall(); };
          const failPlayback = () => { if (finished) return; state.speechError = "Audio panggilan tidak dapat diputar. Periksa koneksi ke server."; renderBanners(); finishCurrent(); };
          audio.addEventListener("ended", finishCurrent, { once: true });
          audio.addEventListener("error", failPlayback, { once: true });
          void audio.play().catch(failPlayback);
        }, 350);
      }
      function speakCalls(calls) {
        if (!calls.length || state.muted) return;
        const sorted = [...calls].sort((a, b) => callTime(a) - callTime(b));
        const existing = new Set(speechQueue.map(callSig));
        for (const call of sorted) { const sig = callSig(call); if (!existing.has(sig)) { speechQueue.push(call); existing.add(sig); } }
        if (speechQueue.length > 6) speechQueue.splice(0, speechQueue.length - 6);
        playNextQueuedCall();
      }

      function applyDisplay(result, checkNew) {
        if (!state.initialized) { state.serverOffset = new Date(result.server_time).getTime() - Date.now(); state.initialized = true; }
        const firstApply = previousCalls.__init !== true;
        state.display = result; state.lastUpdated = result.server_time;
        if (!firstApply) state.lastUpdated = result.server_time;
        const signatures = new Set(((result.called) || []).map(callSig));
        if (checkNew) {
          if (previousCalls.__init !== true) {
            previousCalls.__init = true; previousCalls.clear(); signatures.forEach((s) => previousCalls.add(s));
          } else {
            const newCalls = ((result.called) || []).filter((call) => !previousCalls.has(callSig(call))).sort((a, b) => callTime(b) - callTime(a));
            if (newCalls.length) {
              state.announcement = newCalls.map((call) => `${call.ticket_code} menuju ${call.counter_name}`).join(". ");
              speakCalls(newCalls);
              state.callFlash = newCalls[0];
              if (callFlashTimer) clearTimeout(callFlashTimer);
              callFlashTimer = setTimeout(() => { state.callFlash = null; renderQueue(); }, 6500);
            } else {
              if (state.callFlash && !((result.called) || []).some((call) => call.id === state.callFlash.id)) state.callFlash = null;
            }
            previousCalls.clear(); signatures.forEach((s) => previousCalls.add(s));
          }
        }
      }

      async function loadDisplay(background = false) {
        if (!background) { state.loading = true; if (!state.display) showLoading(); }
        state.error = null;
        try {
          const result = await R.api.display(branchCode);
          applyDisplay(result, true);
          state.loading = false;
          ensureLayoutAndRender();
          scheduleModeSwitch();
        } catch (err) {
          state.loading = false;
          state.error = err;
          if (!state.display) showLoadError(); else renderAll(false);
        }
      }
      function showLoading() {
        contentEl.innerHTML = `<div class="flex flex-1 items-center justify-center">${R.loadingStateHtml("Menghubungkan ke layanan antrian...")}</div>`;
        R.hydrateIcons(contentEl);
      }
      function showLoadError() {
        contentEl.innerHTML = `<div class="mx-auto w-full max-w-xl">${R.errorStateHtml(state.error, 'data-tv-retry=""')}</div>`;
        R.hydrateIcons(contentEl);
      }
      function ensureLayoutAndRender() {
        if (!contentEl.querySelector("[data-tv-shell]")) buildLayout();
        renderAll(false);
        syncVideoTurn();
      }
      function setRightPanelMode(mode) {
        if (state.rightPanelMode === mode) return;
        state.rightPanelMode = mode;
        renderVideoSlot(false); renderKarat();
        scheduleModeSwitch(); syncVideoTurn();
      }
      function scheduleModeSwitch() {
        if (modeTimer) { clearTimeout(modeTimer); modeTimer = null; }
        if (!canShowSecondPhase()) { if (state.rightPanelMode !== "video") { state.rightPanelMode = "video"; renderVideoSlot(false); renderKarat(); } return; }
        const delay = state.rightPanelMode === "video" ? 5 * 60 * 1000 : 3 * 60 * 1000;
        modeTimer = setTimeout(() => { setRightPanelMode(state.rightPanelMode === "video" ? "chart" : "video"); }, delay);
      }

      // ---- video turn ----
      function stopVideoTurn() {
        if (videoTurnCleanup) { videoTurnCleanup(); videoTurnCleanup = null; }
        videoTurnKey = "";
      }
      function syncVideoTurn() {
        const url = videoUrl();
        const ytId = getYouTubeVideoId(url);
        const should = shouldRequestVideoTurn();
        const key = `${branchCode}|${state.videoClientId}|${should}|${ytId || ""}|${url}`;
        if (key === videoTurnKey) return;
        stopVideoTurn(); videoTurnKey = key;
        if (!should || !state.videoClientId) { state.videoTurnGranted = false; renderVideoSlot(false); return; }
        if (ytId) {
          state.resolvedVideo = null; state.videoTurnGranted = true; state.videoTurnPosition = 0; state.videoTurnStatus = "playing"; renderVideoSlot(false); return;
        }
        let active = true, timer = null, inFlight = null, downloadController = null, acquiredSlot = false;
        const releaseSlot = async () => { if (!acquiredSlot) return; acquiredSlot = false; try { await R.api.tvVideoPlayback(branchCode, state.videoClientId, "release"); } catch {} };
        const requestTurn = async () => {
          if (!active) return;
          inFlight = R.api.tvVideoPlayback(branchCode, state.videoClientId, "acquire");
          try {
            const lease = await inFlight;
            if (!active) return;
            acquiredSlot = lease.granted; state.videoTurnPosition = lease.position;
            if (!lease.granted) { state.videoTurnGranted = false; state.videoTurnStatus = "waiting"; if (active) renderVideoSlot(false); timer = setTimeout(() => void requestTurn(), 5000); return; }
            downloadController = new AbortController();
            try {
              const blobUrl = await downloadAndCacheVideo(url, R.mediaUrl(url), downloadController.signal);
              if (!active) { URL.revokeObjectURL(blobUrl); return; }
              state.failedVideoUrl = null;
              if (state.resolvedVideo && state.resolvedVideo.blobUrl && state.resolvedVideo.blobUrl.startsWith("blob:") && state.resolvedVideo.blobUrl !== blobUrl) URL.revokeObjectURL(state.resolvedVideo.blobUrl);
              state.resolvedVideo = { sourceUrl: url, blobUrl };
              state.videoTurnGranted = true; state.videoTurnStatus = "playing";
              renderVideoSlot(true);
            } catch {
              if (!active) return;
              state.failedVideoUrl = null;
              state.resolvedVideo = { sourceUrl: url, blobUrl: R.mediaUrl(url) };
              state.videoTurnGranted = true; state.videoTurnStatus = "playing";
              renderVideoSlot(true);
            } finally { downloadController = null; await releaseSlot(); }
          } catch {
            if (active) { acquiredSlot = false; state.videoTurnGranted = false; state.videoTurnStatus = "unavailable"; renderVideoSlot(false); timer = setTimeout(() => void requestTurn(), 10000); }
          } finally { inFlight = null; }
        };
        (async () => {
          const cachedBlob = await getCachedVideoBlobUrl(url);
          if (!active) { if (cachedBlob) URL.revokeObjectURL(cachedBlob); return; }
          if (cachedBlob) {
            state.failedVideoUrl = null; state.resolvedVideo = { sourceUrl: url, blobUrl: cachedBlob };
            state.videoTurnGranted = true; state.videoTurnPosition = 0; state.videoTurnStatus = "playing";
            renderVideoSlot(true); return;
          }
          const oldCached = await getLatestCachedVideo(url);
          if (!active) { if (oldCached) URL.revokeObjectURL(oldCached.blobUrl); return; }
          state.resolvedVideo = oldCached || null;
          state.videoTurnGranted = false; state.videoTurnStatus = "checking";
          renderVideoSlot(true);
          let hash = 0; for (let i = 0; i < branchCode.length; i++) hash = (hash * 31 + branchCode.charCodeAt(i)) >>> 0;
          const delay = (hash % 15) * 1000 + Math.floor(Math.random() * 2000);
          timer = setTimeout(() => { timer = null; void requestTurn(); }, delay);
        })();
        videoTurnCleanup = () => {
          active = false; if (timer) clearTimeout(timer);
          if (downloadController) downloadController.abort();
          if (acquiredSlot || inFlight) { void (async () => { if (inFlight) await inFlight.catch(() => undefined); await releaseSlot(); })(); }
          if (state.resolvedVideo && state.resolvedVideo.blobUrl && state.resolvedVideo.blobUrl.startsWith("blob:")) { URL.revokeObjectURL(state.resolvedVideo.blobUrl); }
        };
      }

      function setupNow() {
        nowDate = new Date();
        renderClock();
        if (clockTimer) clearInterval(clockTimer);
        clockTimer = setInterval(() => { nowDate = new Date(Date.now() + state.serverOffset); renderClock(); }, 1000);
      }

      root.addEventListener("click", (event) => {
        if (event.target.closest("[data-tv-expand]")) {
          (async () => { try { if (document.fullscreenElement) await document.exitFullscreen(); else await document.documentElement.requestFullscreen(); } catch { state.speechError = "Mode layar penuh tidak tersedia pada browser ini."; renderBanners(); } })();
          return;
        }
        if (event.target.closest("[data-tv-retry]")) { void loadDisplay(false); }
      });
      document.addEventListener("fullscreenchange", () => { state.fullscreen = Boolean(document.fullscreenElement); renderFs(); });
      window.addEventListener("pointerdown", unlockAudio, { passive: true });
      window.addEventListener("touchstart", unlockAudio, { passive: true });
      window.addEventListener("keydown", unlockAudio, { passive: true });
      try { localStorage.removeItem("antrian_tv_muted"); } catch {}

      renderFs();
      setupNow();
      showLoading();
      void loadDisplay(false);
      refreshTimer = setInterval(() => void loadDisplay(true), 300000);

      R.useQueueSocket(`display.${branchCode}`, (message) => {
        if (["connected", "pong"].includes(message.event)) return;
        if (message.data && Array.isArray(message.data.called) && Array.isArray(message.data.next)) {
          applyDisplay(message.data, true);
          state.loading = false; state.error = null;
          ensureLayoutAndRender(); scheduleModeSwitch();
        } else void loadDisplay(true);
      }, { pollInterval: 5000, fallback: () => loadDisplay(true) });
    },
  });
})();
