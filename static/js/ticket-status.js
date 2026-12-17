(function () {
  const R = window.REI;
  const root = document.querySelector("[data-ticket-status]");
  if (!root) return;
  const token = root.getAttribute("data-token") || "";
  const bodyEl = root.querySelector("[data-ts-body]");
  const stepperEl = root.querySelector("[data-ts-stepper]");
  const branchEl = root.querySelector("[data-ts-branch]");
  const modalEl = root.querySelector("[data-ts-modal]");
  const connEl = root.querySelector("[data-ts-conn]");
  const glass = "rounded-3xl border border-white/85 bg-white/65 backdrop-blur-2xl shadow-[0_12px_40px_rgba(15,5,44,0.06),inset_0_1px_0_rgba(255,255,255,0.9)]";
  const steps = ["Menunggu", "Dipanggil", "Selesai"];
  const state = { ticket: null, loading: true, refreshing: false, error: null, cancelOpen: false, cancelling: false, actionError: null, lastUpdated: new Date(), status: "connecting" };

  function esc(v) { return R.escapeHtml(v == null ? "" : String(v)); }
  function pad(n) { return String(n).padStart(2, "0"); }
  function updatedClock(d) { return `${pad(d.getHours())}.${pad(d.getMinutes())}`; }
  function maskPhone(phone) {
    if (!phone) return "-";
    const digits = String(phone).trim();
    if (digits.length <= 6) return digits;
    return `${digits.slice(0, 4)}-xxxx-${digits.slice(-4)}`;
  }
  function connHtml(status) {
    const map = {
      connected: ["Realtime", "bg-emerald-50 text-emerald-700", "bg-emerald-500", true],
      offline: ["Mode polling", "bg-slate-100 text-slate-600", "bg-slate-400", false],
      reconnecting: ["Menghubungkan ulang", "bg-amber-50 text-amber-700", "bg-amber-500", false],
    };
    const cfg = map[status] || ["Menghubungkan", "bg-amber-50 text-amber-700", "bg-amber-500", false];
    return `<span class="inline-flex items-center gap-2 rounded-full px-3 py-1.5 text-[11px] font-extrabold ${cfg[1]}"><span class="h-1.5 w-1.5 rounded-full ${cfg[2]}${cfg[3] ? " animate-pulse" : ""}"></span><span>${cfg[0]}</span></span>`;
  }
  function locationSvg() {
    return `<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" class="shrink-0"><path d="M9 11a3 3 0 1 0 6 0a3 3 0 0 0 -6 0"></path><path d="M17.657 16.657l-4.243 4.243a2 2 0 0 1 -2.827 0l-4.244 -4.243a8 8 0 1 1 11.314 0"></path></svg>`;
  }
  function linkOffSvg() {
    return `<svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" class="shrink-0 text-[#737373]"><path d="M9 15l6 -6"></path><path d="M11 6l.463 -.536a5 5 0 0 1 7.071 7.072l-.534 .464"></path><path d="M13 18l-.397 .534a5.068 5.068 0 0 1 -7.127 0a4.972 4.972 0 0 1 0 -7.071l.524 -.463"></path><path d="M3 3l18 18"></path></svg>`;
  }
  function refreshSvg(spin) {
    return `<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" class="${spin ? "animate-spin" : ""}"><path d="M20 11a8.1 8.1 0 0 0 -15.5 -2m-.5 -4v4h4"></path><path d="M4 13a8.1 8.1 0 0 0 15.5 2m.5 4v-4h-4"></path></svg>`;
  }

  function stepIndex() {
    if (!state.ticket) return 0;
    if (state.ticket.status === "completed") return 2;
    if (state.ticket.status === "called" || state.ticket.status === "serving") return 1;
    return 0;
  }
  function isExpiredOrGone() {
    if (state.error instanceof R.ApiError && state.error.status === 410) return true;
    if (!state.error) return false;
    const msg = R.errorMessage(state.error).toLowerCase();
    return msg.includes("tidak aktif") || msg.includes("hangus") || msg.includes("kedaluwarsa");
  }

  function renderStepper() {
    const t = state.ticket;
    if (!t || t.status === "skipped" || t.status === "cancelled") { stepperEl.innerHTML = ""; return; }
    const idx = stepIndex();
    stepperEl.innerHTML = `<nav aria-label="Progres antrian" class="py-1"><ol class="m-0 flex list-none p-0">${steps.map((label, i) => {
      const isDone = i < idx, isCurrent = i === idx;
      const line = i > 0 ? `<span aria-hidden="true" class="absolute right-[calc(50%+18px)] top-[13px] h-[2px] w-[calc(100%-36px)] overflow-hidden rounded-full bg-[#e5e5e5]"><span class="block h-full bg-[#371f76] transition-all duration-500 ${isDone || isCurrent ? "w-full" : "w-0"}"></span></span>` : "";
      const dotCls = isDone || isCurrent ? "border-[#371f76] bg-[#371f76] text-white" : "border-[#d4d4d4] bg-white text-[#737373]";
      const labelCls = isCurrent ? "font-semibold text-[#0f052c]" : isDone ? "font-medium text-[#371f76]" : "font-medium text-[#737373]";
      return `<li class="relative flex flex-1 flex-col items-center gap-1.5">${line}<span class="relative z-10 flex h-7 w-7 items-center justify-center rounded-full border text-xs font-semibold transition-all ${dotCls}${isCurrent ? " ring-4 ring-[#d7d4fc]" : ""}">${isDone ? R.icon("check") : i + 1}</span><span class="text-xs sm:text-sm ${labelCls}">${label}</span></li>`;
    }).join("")}</ol></nav>`;
  }

  function renderBranch() {
    const name = state.ticket && state.ticket.branch_name;
    branchEl.innerHTML = name ? `<p class="mt-1 flex items-center gap-1.5 text-[15px] leading-snug text-[#525252]">${locationSvg()}<span>${esc(name)}</span></p>` : "";
  }

  function detailRows(t) {
    const rows = [];
    if (t.customer_name) rows.push(["Nama", t.customer_name]);
    if (t.phone) rows.push(["Nomor HP", maskPhone(t.phone)]);
    const raw = (t.service && t.service.name ? t.service.name : "").trim();
    rows.push(["Layanan", raw ? raw.charAt(0).toUpperCase() + raw.slice(1).toLowerCase() : "-"]);
    if (t.counter && t.counter.name && t.status !== "called") rows.push(["Counter", t.counter.name]);
    rows.push(["Waktu ambil nomor", R.formatDateTime(t.queued_at)]);
    return rows;
  }

  function renderBody() {
    const t = state.ticket;
    if (state.loading) {
      bodyEl.innerHTML = `<div class="${glass} p-6">${R.loadingStateHtml("Mencari tiket Anda...")}</div>`;
      return;
    }
    if (state.error) {
      if (isExpiredOrGone()) {
        bodyEl.innerHTML = `<div class="${glass} p-6 text-left"><div class="flex items-center gap-2.5">${linkOffSvg()}<h2 class="text-base font-semibold text-[#0f052c]">Antrian sudah tidak aktif</h2></div><p class="mt-2 text-sm leading-relaxed text-[#525252]">Silakan ambil nomor antrian baru di cabang Raja Emas Indonesia.</p></div>`;
      } else {
        bodyEl.innerHTML = `<div class="${glass} p-6">${R.errorStateHtml(state.error, 'data-ts-retry=""')}</div>`;
        R.hydrateIcons(bodyEl);
      }
      return;
    }
    if (!t) {
      bodyEl.innerHTML = `<div class="${glass} p-6">${R.emptyStateHtml("ticket", "Tiket tidak ditemukan", "Periksa kembali tautan yang Anda buka atau hubungi petugas di cabang.")}</div>`;
      R.hydrateIcons(bodyEl);
      return;
    }
    const ahead = Math.max(0, t.position - 1);
    let primary = "";
    if (t.status === "waiting") {
      primary = `<section aria-labelledby="my-no" aria-live="polite" class="${glass} flex flex-col gap-4 p-5 sm:p-6"><div class="flex flex-col items-center text-center"><p id="my-no" class="text-base text-[#525252]">Nomor antrian kamu</p><p class="mt-0.5 text-[58px] font-semibold leading-[1.1] tracking-[-2px] text-[#371f76] sm:text-[64px]">${esc(t.ticket_code)}</p></div><div role="presentation" class="h-px bg-[#eceafe]"></div><div class="grid grid-cols-[minmax(0,1fr)_1px_minmax(0,1fr)] gap-4"><div class="flex flex-col gap-0.5"><p class="text-sm text-[#525252] sm:text-[15px]">Antrian saat ini</p><p class="text-2xl font-semibold leading-tight text-[#0f052c] sm:text-[28px]">${esc(t.current_serving_code || "-")}</p></div><span aria-hidden="true" class="bg-[#eceafe]"></span><div class="flex flex-col gap-0.5"><p class="text-sm text-[#525252] sm:text-[15px]">Antrian di depan</p><p class="text-2xl font-semibold leading-tight text-[#0f052c] sm:text-[28px]">${ahead} <span class="text-sm font-normal text-[#525252] sm:text-base">orang</span></p></div></div><hr class="m-0 border-0 border-t border-dashed border-[#d7d4fc]"><div class="flex items-center justify-between gap-3"><p class="text-sm text-[#525252] sm:text-[15px]">Estimasi waktu tunggu</p><p class="text-base font-semibold text-[#0f052c] sm:text-lg">${esc(R.minutesLabel(t.estimate_minutes))}</p></div><button type="button" data-ts-refresh="" ${state.refreshing ? "disabled" : ""} class="flex items-center justify-center gap-1.5 text-[13px] text-[#737373] transition hover:text-[#371f76]">${refreshSvg(state.refreshing)}<span>Diperbarui ${updatedClock(state.lastUpdated)}</span></button></section>`;
    } else if (t.status === "called" || t.status === "serving") {
      primary = `<section aria-live="polite" class="${glass} flex flex-col items-center gap-1.5 p-6 text-center shadow-[0_0_0_4px_rgba(114,85,215,0.18),0_12px_40px_rgba(15,5,44,0.06)] sm:p-8"><span class="inline-flex items-center gap-1.5 text-base font-medium text-[#15803d]">${R.icon("circleCheck")}${t.status === "serving" ? "Nomor kamu sedang dilayani" : "Nomor kamu sedang dipanggil"}</span><p class="mt-0.5 text-[58px] font-semibold leading-[1.1] tracking-[-2px] text-[#371f76] sm:text-[64px]">${esc(t.ticket_code)}</p><p class="mt-1 flex items-center gap-2.5 text-2xl font-bold text-[#724f10] sm:text-[28px]"><span aria-hidden="true" class="h-[3px] w-5 rounded-full bg-[#724f10]"></span><span>${esc((t.counter && t.counter.name) || "Counter tujuan")}</span><span aria-hidden="true" class="h-[3px] w-5 rounded-full bg-[#724f10]"></span></p>${t.call_count > 1 && t.status === "called" ? `<p class="mt-1 text-xs font-medium text-[#525252]">Panggilan ke-${esc(t.call_count)} · Segera menuju counter</p>` : ""}</section>`;
    } else if (t.status === "completed") {
      primary = `<section aria-label="Pelayanan selesai" class="${glass} flex flex-col gap-3 p-5 text-center sm:p-6"><p class="text-[15px] font-semibold text-[#371f76]">Pelayanan selesai. Terima kasih sudah berkunjung ke Raja Emas Indonesia.</p></section>`;
    } else if (t.status === "skipped") {
      primary = R.alertHtml("warning", "Antrian sudah terlewat", "Nomor antrian Anda sudah terlewat. Silakan hubungi petugas counter untuk konfirmasi atau ambil nomor antrian baru.");
    } else if (t.status === "cancelled") {
      primary = R.alertHtml("danger", "Tiket telah dibatalkan", "Nomor antrian ini tidak dapat digunakan kembali. Silakan ambil tiket baru bila masih membutuhkan layanan.");
    }
    const rows = detailRows(t);
    const detail = `<section aria-labelledby="dt-heading" class="${glass} flex flex-col gap-3 p-5 sm:p-6"><h2 id="dt-heading" class="text-lg font-bold text-[#0f052c]">Detail antrian</h2><dl class="m-0 flex flex-col">${rows.map((row, i) => `<div><div class="flex items-start justify-between gap-3 py-2.5"><dt class="shrink-0 text-[15px] text-[#525252]">${esc(row[0])}</dt><dd class="m-0 text-right text-[15px] font-medium text-[#0f052c]">${esc(row[1])}</dd></div>${i < rows.length - 1 ? '<div role="presentation" class="h-px bg-[#eceafe]"></div>' : ""}</div>`).join("")}</dl></section>`;
    const cancel = t.status === "waiting" ? `<div class="flex flex-col gap-3">${state.actionError ? R.alertHtml("danger", null, esc(state.actionError)) : ""}<button type="button" data-ts-cancel-open="" class="inline-flex h-12 w-full items-center justify-center rounded-full border border-[#dc2626] bg-transparent px-5 text-sm font-semibold text-[#b91c1c] transition hover:bg-red-50/70 focus-visible:outline-none focus-visible:ring-4 focus-visible:ring-red-200">Batalkan antrian</button></div>` : "";
    bodyEl.innerHTML = `<div class="grid gap-4 md:grid-cols-[1.15fr_0.85fr] md:items-start md:gap-6"><div class="flex flex-col gap-4">${primary}</div><div class="flex flex-col gap-5">${detail}${cancel}</div></div>`;
    R.hydrateIcons(bodyEl);
  }

  function renderModal() {
    if (!state.cancelOpen) { modalEl.innerHTML = ""; return; }
    modalEl.innerHTML = `<div class="fixed inset-0 z-50 flex items-center justify-center p-6"><button type="button" aria-label="Tutup" data-ts-cancel-close="" class="absolute inset-0 bg-[#0f052c]/40 backdrop-blur-[2px]"></button><section role="dialog" aria-modal="true" aria-labelledby="cx-t" class="relative w-full max-w-sm rounded-3xl bg-white p-6 shadow-[0_24px_64px_rgba(15,5,44,0.24)]"><h2 id="cx-t" class="text-xl font-bold text-[#0f052c]">Batalkan antrian?</h2><p class="mt-2 text-sm leading-relaxed text-[#525252]">Nomor antrian kamu akan dihapus. Kamu perlu mengambil nomor antrian baru jika ingin dilayani.</p>${state.actionError ? `<div class="mt-3">${R.alertHtml("danger", null, esc(state.actionError))}</div>` : ""}<div class="mt-5 grid grid-cols-2 gap-3"><button type="button" data-ts-cancel-confirm="" ${state.cancelling ? "disabled" : ""} class="inline-flex h-10 w-full items-center justify-center rounded-full border border-[#dc2626] bg-transparent px-4 text-sm font-semibold text-[#b91c1c] transition hover:bg-red-50 disabled:opacity-40">${state.cancelling ? "Membatalkan..." : "Ya, batalkan"}</button><button type="button" data-ts-cancel-close="" ${state.cancelling ? "disabled" : ""} class="inline-flex h-10 w-full items-center justify-center rounded-full bg-[#371f76] px-4 text-sm font-semibold text-[#f6f6ff] transition hover:bg-[#5436aa] disabled:opacity-40">Kembali</button></div></section></div>`;
    R.hydrateIcons(modalEl);
  }

  function render() {
    renderBranch();
    renderStepper();
    renderBody();
    renderModal();
  }

  async function loadTicket(background = false) {
    if (background) state.refreshing = true; else state.loading = true;
    state.error = null;
    renderBody();
    try {
      const result = await R.api.ticket(token);
      state.ticket = result;
      state.lastUpdated = new Date();
    } catch (err) {
      state.ticket = null;
      state.error = err;
    } finally {
      state.loading = false;
      state.refreshing = false;
      render();
    }
  }

  async function cancelTicket() {
    if (state.cancelling) return;
    state.cancelling = true;
    state.actionError = null;
    renderModal();
    try {
      const result = await R.api.cancelTicket(token);
      state.ticket = state.ticket ? Object.assign({}, state.ticket, result.ticket) : state.ticket;
      state.cancelOpen = false;
    } catch (err) {
      state.actionError = R.errorMessage(err);
      if (err instanceof R.ApiError && err.status === 409) void loadTicket(true);
    } finally {
      state.cancelling = false;
      render();
    }
  }

  root.addEventListener("click", (event) => {
    const el = event.target.closest("[data-ts-refresh],[data-ts-retry],[data-ts-cancel-open],[data-ts-cancel-close],[data-ts-cancel-confirm]");
    if (!el) return;
    if (el.hasAttribute("data-ts-refresh") || el.hasAttribute("data-ts-retry")) void loadTicket(el.hasAttribute("data-ts-retry") ? false : true);
    else if (el.hasAttribute("data-ts-cancel-open")) { state.cancelOpen = true; state.actionError = null; renderModal(); }
    else if (el.hasAttribute("data-ts-cancel-close")) { if (!state.cancelling) { state.cancelOpen = false; renderModal(); } }
    else if (el.hasAttribute("data-ts-cancel-confirm")) void cancelTicket();
  });

  connEl.innerHTML = connHtml("connecting");
  loadTicket();
  R.useQueueSocket(`ticket.${token}`, (message) => {
    if (!["connected", "pong"].includes(message.event)) void loadTicket(true);
  }, { pollInterval: 15000, fallback: () => loadTicket(true), onStatus: (status) => { state.status = status; if (connEl) connEl.innerHTML = connHtml(status); } });
})();
