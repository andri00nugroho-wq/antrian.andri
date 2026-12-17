(function () {
  "use strict";
  const R = window.REI;
  const esc = R.escapeHtml;

  const TABLE_HEAD = "px-4 py-3 text-left text-[10px] font-extrabold uppercase tracking-[0.12em] text-muted";
  const TABLE_CELL = "px-4 py-4 align-middle text-sm text-ink";
  const CARD_BASE = "rounded-2xl border border-line bg-white shadow-[0_12px_40px_-24px_rgba(15,5,44,0.28)]";
  const TICKET_STATUS_OPTIONS = [
    { value: "waiting", label: "Menunggu" },
    { value: "called", label: "Dipanggil" },
    { value: "serving", label: "Dilayani" },
    { value: "completed", label: "Selesai" },
    { value: "skipped", label: "Dilewati" },
    { value: "cancelled", label: "Dibatalkan" },
  ];

  function card(inner, cls) {
    return `<section class="${CARD_BASE}${cls ? ` ${cls}` : ""}">${inner}</section>`;
  }
  function button(o = {}) {
    const variant = o.variant || "primary";
    const size = o.size || "md";
    const cls = R.buttonClasses(variant, size, o.className || "");
    const iconHtml = o.loading ? R.icon("spinner", "", "sm", true) : o.icon ? R.icon(o.icon) : "";
    const type = o.type || "button";
    const extraAttrs = o.attrs ? ` ${o.attrs}` : "";
    const disabled = o.disabled || o.loading;
    return `<button type="${type}" class="${cls}"${disabled ? " disabled" : ""}${o.loading ? ' aria-busy="true"' : ""}${extraAttrs}>${iconHtml}${o.label || ""}</button>`;
  }
  function buttonLink(o = {}) {
    const variant = o.variant || "primary";
    const size = o.size || "md";
    const cls = R.buttonClasses(variant, size, o.className || "");
    const iconHtml = o.icon ? R.icon(o.icon) : "";
    const attrs = `${o.target ? ` target="${esc(o.target)}"` : ""}${o.rel ? ` rel="${esc(o.rel)}"` : ""}${o.ariaLabel ? ` aria-label="${esc(o.ariaLabel)}"` : ""}`;
    return `<a href="${esc(o.href)}" class="${cls}"${attrs}>${iconHtml}${o.label || ""}</a>`;
  }
  function alert(tone, body, title, className) {
    return R.alertHtml(tone || "info", title || null, body, className || "");
  }
  function noticeAlert(notice, dismissAttr) {
    if (!notice) return "";
    return alert(notice.tone, `<div class="flex items-start justify-between gap-4"><p>${esc(notice.message)}</p>${button({ variant: "ghost", size: "sm", icon: "xmark", className: "-mr-2 -mt-2 shrink-0", attrs: `${dismissAttr || "data-notice-dismiss"} aria-label="Tutup pemberitahuan"` })}</div>`, notice.tone === "success" ? "Berhasil" : "Tindakan gagal", "mb-4");
  }
  function activeBadge(active) { return R.badgeHtml(active ? "success" : "neutral", active ? "Aktif" : "Nonaktif"); }
  function checkbox(o) {
    return `<div class="flex items-start gap-3 rounded-xl border border-line bg-slate-50/70 p-4${o.disabled ? " opacity-70" : ""}"><input id="${esc(o.id)}" type="checkbox"${o.checked ? " checked" : ""}${o.disabled ? " disabled" : ""} class="mt-0.5 h-4 w-4 shrink-0 rounded border-line text-brand focus:ring-brand"><div><label for="${esc(o.id)}" class="text-sm font-extrabold text-ink">${esc(o.label)}</label>${o.description ? `<p class="mt-0.5 text-xs leading-relaxed text-muted">${esc(o.description)}</p>` : ""}</div></div>`;
  }
  function field(o) {
    let trailing = "";
    if (o.required) trailing = '<span class="text-red-500" aria-hidden="true">*</span>';
    else if (o.optionalMarker !== false) trailing = '<span class="text-xs font-semibold text-muted">(opsional)</span>';
    let hint = "";
    if (o.error) hint = `<p class="flex items-center gap-1.5 text-xs font-bold text-red-600">${R.icon("warning")}${esc(o.error)}</p>`;
    else if (o.hint) hint = `<p class="text-xs leading-relaxed text-muted">${esc(o.hint)}</p>`;
    return `<div class="space-y-2${o.className ? ` ${o.className}` : ""}"><label for="${esc(o.htmlFor)}" class="flex items-center gap-1 text-sm font-extrabold text-ink">${esc(o.label)}${trailing}</label>${o.children}${hint}</div>`;
  }
  function textAttrs(o) {
    let s = "";
    if (o.id) s += ` id="${esc(o.id)}"`;
    if (o.name) s += ` name="${esc(o.name)}"`;
    if (o.placeholder) s += ` placeholder="${esc(o.placeholder)}"`;
    if (o.value !== undefined && o.value !== null) s += ` value="${esc(o.value)}"`;
    if (o.disabled) s += " disabled";
    if (o.required) s += " required";
    if (o.readOnly) s += " readonly";
    if (o.maxLength) s += ` maxlength="${o.maxLength}"`;
    if (o.minLength) s += ` minlength="${o.minLength}"`;
    if (o.min !== undefined) s += ` min="${esc(o.min)}"`;
    if (o.max !== undefined) s += ` max="${esc(o.max)}"`;
    if (o.step !== undefined) s += ` step="${esc(o.step)}"`;
    if (o.autoComplete) s += ` autocomplete="${esc(o.autoComplete)}"`;
    if (o.inputMode) s += ` inputmode="${esc(o.inputMode)}"`;
    if (o.rows) s += ` rows="${o.rows}"`;
    if (o.cols) s += ` cols="${o.cols}"`;
    if (o.accept) s += ` accept="${esc(o.accept)}"`;
    s += o.attrs ? ` ${o.attrs}` : "";
    return s;
  }
  function input(o = {}) {
    return `<input type="${o.type || "text"}"${textAttrs(o)} class="form-control${o.className ? ` ${o.className}` : ""}">`;
  }
  function select(o = {}) {
    const opts = (o.options || []).map((item) => {
      const v = typeof item === "string" ? item : item.value;
      const l = typeof item === "string" ? item : item.label;
      return `<option value="${esc(v)}"${String(v) === String(o.value ?? "") ? " selected" : ""}>${esc(l)}</option>`;
    }).join("");
    return `<select${textAttrs(o)} class="form-control appearance-none bg-[length:16px] bg-[right_1rem_center] bg-no-repeat pr-10${o.className ? ` ${o.className}` : ""}">${opts}</select>`;
  }
  function textarea(o = {}) {
    const value = o.value === undefined || o.value === null ? "" : esc(o.value);
    return `<textarea${textAttrs(o)} class="form-control min-h-24 resize-y${o.className ? ` ${o.className}` : ""}">${value}</textarea>`;
  }
  function loading(label) { return R.loadingStateHtml(label || "Memuat data..."); }
  function errorState(error, retryAttr) {
    const retry = retryAttr ? button({ variant: "outline", size: "sm", icon: "refresh", label: "Coba lagi", className: "mt-3", attrs: retryAttr }) : "";
    return alert("danger", `<p>${esc(R.errorMessage(error))}</p>${retry}`, "Data belum dapat dimuat");
  }
  function empty(ic, title, description, action) { return R.emptyStateHtml(ic || "ticket", title, description, action || ""); }
  function pageHeader(o) {
    return `<div class="mb-6 flex flex-col justify-between gap-4 lg:flex-row lg:items-end"><div>${o.eyebrow ? `<p class="mb-1 text-xs font-extrabold uppercase tracking-[0.16em] text-brand">${esc(o.eyebrow)}</p>` : ""}<h1 class="text-2xl font-black tracking-tight text-ink sm:text-3xl">${esc(o.title)}</h1>${o.description ? `<p class="mt-1.5 max-w-2xl text-sm leading-relaxed text-muted">${esc(o.description)}</p>` : ""}</div>${o.actions ? `<div class="flex flex-wrap items-center gap-2">${o.actions}</div>` : ""}</div>`;
  }
  function statCard(o) {
    const styles = { brand: "bg-brand-soft text-brand", gold: "bg-gold-soft text-gold-dark", blue: "bg-blue-50 text-blue-600", navy: "bg-slate-100 text-navy", red: "bg-red-50 text-red-600" }[o.tone || "brand"];
    return card(`<div class="flex items-start justify-between gap-3"><div><p class="text-xs font-extrabold uppercase tracking-wider text-muted">${esc(o.label)}</p><p class="mt-2 text-3xl font-black tracking-tight text-ink">${esc(o.value)}</p>${o.detail ? `<p class="mt-1 text-xs text-muted">${esc(o.detail)}</p>` : ""}</div><span class="flex h-11 w-11 shrink-0 items-center justify-center rounded-xl text-lg ${styles}">${R.icon(o.icon, "", "lg")}</span></div>`, "p-5");
  }
  function refreshButton(loading, attr) {
    return button({ variant: "outline", icon: "refresh", loading: !!loading, label: "Segarkan", attrs: attr || "data-refresh" });
  }
  function businessDateInputValue() {
    const parts = new Intl.DateTimeFormat("en-US", { timeZone: "Asia/Jakarta", year: "numeric", month: "2-digit", day: "2-digit" }).formatToParts(new Date());
    const val = (type) => (parts.find((p) => p.type === type) || {}).value || "";
    return `${val("year")}-${val("month")}-${val("day")}`;
  }
  function kioskBackground() {
    return `<div aria-hidden="true" class="pointer-events-none fixed inset-0 overflow-hidden"><div class="absolute -left-56 -top-96 h-[820px] w-[820px] rounded-full" style="background:radial-gradient(circle, rgba(146,128,238,0.22) 0%, rgba(146,128,238,0.08) 40%, rgba(146,128,238,0) 70%)"></div><div class="absolute -bottom-80 -right-60 h-[860px] w-[860px] rounded-full" style="background:radial-gradient(circle, rgba(225,193,98,0.24) 0%, rgba(225,193,98,0.08) 40%, rgba(225,193,98,0) 70%)"></div><svg class="h-full w-full" viewBox="0 0 1280 800" preserveAspectRatio="xMidYMid slice"><defs><pattern id="bgKawungKiosk" width="72" height="72" patternUnits="userSpaceOnUse"><g fill="none" stroke="#b78e1a" stroke-width="1.2"><ellipse cx="36" cy="17" rx="8" ry="14"></ellipse><ellipse cx="36" cy="55" rx="8" ry="14"></ellipse><ellipse cx="17" cy="36" rx="14" ry="8"></ellipse><ellipse cx="55" cy="36" rx="14" ry="8"></ellipse><circle cx="0" cy="0" r="3"></circle><circle cx="72" cy="0" r="3"></circle><circle cx="0" cy="72" r="3"></circle><circle cx="72" cy="72" r="3"></circle></g><circle cx="36" cy="36" r="2.5" fill="#b78e1a"></circle></pattern><radialGradient id="bgKawungFadeG" cx="58%" cy="56%" r="72%"><stop offset="0" stop-color="#000"></stop><stop offset=".38" stop-color="#2a2a2a"></stop><stop offset="1" stop-color="#fff"></stop></radialGradient><mask id="bgKawungMask"><rect width="1280" height="800" fill="url(#bgKawungFadeG)"></rect></mask></defs><rect width="1280" height="800" fill="url(#bgKawungKiosk)" opacity=".32" mask="url(#bgKawungMask)"></rect></svg></div>`;
  }
  function brandMark(cls) {
    return `<span class="relative flex shrink-0 items-center justify-center overflow-hidden rounded-xl bg-[#0f052c]/65 backdrop-blur-sm ${cls || ""}"><img src="/logo-rei-2.webp?v=985a0628" alt="Logo Raja Emas Indonesia" class="object-contain p-1"></span>`;
  }
  function cardTableHead(cols) {
    return `<thead class="bg-[#faf9fc]"><tr>${cols.map((c) => `<th class="${TABLE_HEAD}">${esc(c)}</th>`).join("")}</tr></thead>`;
  }
  function goldPrices(data, inverse) {
    const currency = new Intl.NumberFormat("id-ID", { style: "currency", currency: data.mata_uang || "IDR", maximumFractionDigits: 0 });
    let out = `<div class="space-y-6"><div class="flex flex-wrap items-center justify-between gap-2 text-xs font-bold ${inverse ? "text-slate-400" : "text-muted"}"><span>Diperbarui ${esc(R.formatDateTime(data.diperbarui))}</span><span>Per ${esc(data.satuan)} · ${esc(data.mata_uang)}</span></div>`;
    for (const [tableId, table] of Object.entries(data.tabel || {})) {
      out += `<section aria-labelledby="gold-table-${inverse ? "tv" : "admin"}-${esc(tableId)}"><h2 id="gold-table-${inverse ? "tv" : "admin"}-${esc(tableId)}" class="mb-3 text-sm font-extrabold uppercase tracking-[0.16em] ${inverse ? "text-slate-400" : "text-[#8A6914]"}">${esc(table.judul)}</h2><div class="grid gap-4 md:grid-cols-2 2xl:grid-cols-4">`;
      for (const region of table.wilayah || []) {
        const showKadar = (table.kolom || []).includes("kadar");
        const showKarat = (table.kolom || []).includes("karat");
        out += `<article class="overflow-hidden rounded-2xl border ${inverse ? "border-white/10 bg-white/[0.04]" : "border-[#D5D7DC] bg-white shadow-sm"}"><h3 class="border-b px-4 py-3 text-sm font-black ${inverse ? "border-white/10 text-white" : "border-[#E2E4E9] bg-gradient-to-r from-[#F3F4F6] to-[#E5E7EB] text-[#272A30]"}">${esc(region.nama)}</h3><div class="max-h-[22rem] overflow-auto"><table class="w-full border-collapse text-left"><caption class="sr-only">Harga emas untuk ${esc(region.nama)}</caption><thead class="sticky top-0 z-10 ${inverse ? "bg-navy-soft" : "bg-[#F7F8FA]"}"><tr><th scope="col" class="px-3 py-2 text-[9px] font-black uppercase tracking-wider ${inverse ? "text-slate-400" : "text-slate-500"}">Produk</th>${showKadar ? `<th scope="col" class="px-3 py-2 text-[9px] font-black uppercase tracking-wider ${inverse ? "text-slate-400" : "text-slate-500"}">Kadar</th>` : ""}${showKarat ? `<th scope="col" class="px-3 py-2 text-[9px] font-black uppercase tracking-wider ${inverse ? "text-slate-400" : "text-slate-500"}">Karat</th>` : ""}<th scope="col" class="px-3 py-2 text-right text-[9px] font-black uppercase tracking-wider ${inverse ? "text-slate-400" : "text-slate-500"}">Harga</th></tr></thead><tbody class="divide-y ${inverse ? "divide-white/5" : "divide-[#ECEDF0]"}">`;
        (region.harga || []).forEach((row, index) => {
          out += `<tr${!inverse && index === 0 ? ' class="bg-[#FEFCE8]/70"' : ""}><td class="px-3 py-2.5 text-xs font-extrabold ${inverse ? "text-white" : "text-[#272A30]"}">${esc(R.formatGoldProductName(row.produk))}</td>${showKadar ? `<td class="whitespace-nowrap px-3 py-2.5 text-[11px] ${inverse ? "text-slate-400" : "text-slate-500"}">${esc(row.kadar || "-")}</td>` : ""}${showKarat ? `<td class="whitespace-nowrap px-3 py-2.5 text-[11px] ${inverse ? "text-slate-400" : "text-slate-500"}">${esc(row.karat || "-")}</td>` : ""}<td class="whitespace-nowrap px-3 py-2.5 text-right text-xs font-black ${inverse ? "text-gold" : "text-[#B48212]"}">${esc(row.harga_format || currency.format(row.harga))}</td></tr>`;
        });
        out += `</tbody></table></div></article>`;
      }
      out += `</div></section>`;
    }
    return out + "</div>";
  }

  function escapeAttrSelector(value) {
    return String(value).replace(/\\/g, "\\\\").replace(/"/g, '\\"');
  }

  class ModalManager {
    constructor(host) {
      this.host = host;
      this.open = false;
      this.spec = null;
      this.prevFocus = null;
      this.prevOverflow = "";
      this.sig = "";
      this._onKey = this._onKey.bind(this);
      this.host.addEventListener("mousedown", (event) => {
        if (!this.open || !this.spec) return;
        if (event.target === event.currentTarget) {
          const cb = this.spec.onBackdrop;
          if (cb) cb();
        }
      });
      this.host.addEventListener("click", (event) => {
        const closeEl = event.target.closest("[data-modal-close]");
        if (!closeEl || !this.open || !this.spec) return;
        if (closeEl.disabled) return;
        if (this.spec.onClose) this.spec.onClose();
      });
    }
    _onKey(event) {
      if (!this.open || !this.spec) return;
      if (event.key === "Escape") {
        if (this.spec.onEscape) this.spec.onEscape(); else if (this.spec.onClose) this.spec.onClose();
        return;
      }
      if (event.key !== "Tab") return;
      const elements = this._focusable();
      if (!elements.length) return;
      const first = elements[0];
      const last = elements[elements.length - 1];
      if (event.shiftKey && document.activeElement === first) { event.preventDefault(); last.focus(); }
      else if (!event.shiftKey && document.activeElement === last) { event.preventDefault(); first.focus(); }
    }
    _focusable() {
      const panel = this.host.querySelector("[role='dialog']");
      if (!panel) return [];
      return Array.from(panel.querySelectorAll('button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), a[href], [tabindex]:not([tabindex="-1"])'));
    }
    render(spec, sig, force) {
      const isNew = !this.open;
      if (!isNew && !force && sig === this.sig) { this.spec = spec; return; }
      const active = document.activeElement;
      const activeId = active && active.id ? active.id : "";
      const activeAttr = active && active.getAttribute ? active.getAttribute("data-modal-keep-focus") : "";
      if (isNew) {
        this.open = true;
        this.prevFocus = active;
        this.prevOverflow = document.body.style.overflow;
        document.body.style.overflow = "hidden";
        document.addEventListener("keydown", this._onKey);
      }
      this.spec = spec;
      this.sig = sig;
      const widths = { sm: "max-w-md", md: "max-w-xl", lg: "max-w-3xl" }[spec.size || "md"];
      const titleId = "modal-title";
      const descId = "modal-desc";
      let header = `<div class="flex items-start justify-between gap-4 px-6 py-5${spec.hideHeaderDivider ? "" : " border-b border-line"}"><div><h2 id="${titleId}" class="text-lg font-black text-ink">${esc(spec.title)}</h2>${spec.description ? `<p id="${descId}" class="mt-1 text-sm leading-relaxed text-muted">${esc(spec.description)}</p>` : ""}</div>${spec.hideCloseButton ? "" : button({ variant: "ghost", size: "icon", icon: "xmark", className: "-mr-2 -mt-1 shrink-0", attrs: `data-modal-close aria-label="Tutup dialog"` })}</div>`;
      const footer = spec.footer ? `<div class="flex flex-wrap justify-end gap-2 border-t border-line bg-slate-50/70 px-6 py-4">${spec.footer}</div>` : "";
      this.host.innerHTML = `<div class="fixed inset-0 z-[100] flex items-end justify-center bg-navy/60 p-0 backdrop-blur-sm sm:items-center sm:p-4"><div role="dialog" aria-modal="true" aria-labelledby="${titleId}"${spec.description ? ` aria-describedby="${descId}"` : ""} class="max-h-[92dvh] w-full overflow-y-auto rounded-t-3xl bg-white shadow-2xl sm:rounded-2xl ${widths}">${header}<div class="px-6 py-5">${spec.body || ""}</div>${footer}</div></div>`;
      R.hydrateIcons(this.host);
      if (isNew) {
        const elements = this._focusable();
        if (elements.length) elements[0].focus();
      } else {
        let target = null;
        if (activeAttr) target = this.host.querySelector(`[data-modal-keep-focus="${escapeAttrSelector(activeAttr)}"]`);
        if (!target && activeId) target = this.host.querySelector(`#${CSS.escape(activeId)}`);
        if (target) target.focus();
      }
    }
    close() {
      if (!this.open) return;
      this.open = false;
      this.spec = null;
      this.sig = "";
      this.host.innerHTML = "";
      document.body.style.overflow = this.prevOverflow;
      document.removeEventListener("keydown", this._onKey);
      if (this.prevFocus && typeof this.prevFocus.focus === "function") {
        try { this.prevFocus.focus(); } catch {}
      }
      this.prevFocus = null;
    }
    destroy() { this.close(); }
  }

  function setDateInputKeepingFocus(el, value) {
    // helper for date input focused updates
    el.value = value;
  }

  window.REICommon = {
    TABLE_HEAD, TABLE_CELL, CARD_BASE, TICKET_STATUS_OPTIONS,
    card, button, buttonLink, alert, noticeAlert, activeBadge, checkbox, field, input, select, textarea,
    loading, errorState, empty, pageHeader, statCard, refreshButton, businessDateInputValue, kioskBackground, brandMark,
    cardTableHead, goldPrices, ModalManager, setDateInputKeepingFocus,
  };
})();
