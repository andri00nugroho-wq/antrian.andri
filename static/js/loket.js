(function () {
  const R = window.REI;
  const esc = R.escapeHtml;

  function formatSentenceCase(value) {
    const trimmed = String(value == null ? "" : value).trim();
    if (!trimmed) return trimmed;
    const lower = trimmed.toLocaleLowerCase("id-ID");
    return lower.charAt(0).toLocaleUpperCase("id-ID") + lower.slice(1);
  }
  function formatLocationEnDash(value) {
    return (value || "Lokasi cabang")
      .replace(/^Raja Emas Indonesia\s*[-\u2013]\s*/i, "")
      .replace(/\s*-\s*/g, " \u2013 ");
  }
  function formatRunningTimer(startIso, nowMs) {
    const elapsedSec = Math.max(0, Math.floor((nowMs - new Date(startIso).getTime()) / 1000));
    const mins = Math.floor(elapsedSec / 60);
    const secs = elapsedSec % 60;
    return `${String(mins).padStart(2, "0")}:${String(secs).padStart(2, "0")}`;
  }
  function pad2(n) { return String(n).padStart(2, "0"); }

  function kioskBackground() {
    return `<div aria-hidden="true" class="pointer-events-none fixed inset-0 overflow-hidden"><div class="absolute -left-56 -top-96 h-[820px] w-[820px] rounded-full" style="background: radial-gradient(circle, rgba(146,128,238,0.22) 0%, rgba(146,128,238,0.08) 40%, rgba(146,128,238,0) 70%)"></div><div class="absolute -bottom-80 -right-60 h-[860px] w-[860px] rounded-full" style="background: radial-gradient(circle, rgba(225,193,98,0.24) 0%, rgba(225,193,98,0.08) 40%, rgba(225,193,98,0) 70%)"></div><svg class="h-full w-full" viewBox="0 0 1280 800" preserveAspectRatio="xMidYMid slice"><defs><pattern id="bgKawungKiosk" width="72" height="72" patternUnits="userSpaceOnUse"><g fill="none" stroke="#b78e1a" stroke-width="1.2"><ellipse cx="36" cy="17" rx="8" ry="14"></ellipse><ellipse cx="36" cy="55" rx="8" ry="14"></ellipse><ellipse cx="17" cy="36" rx="14" ry="8"></ellipse><ellipse cx="55" cy="36" rx="14" ry="8"></ellipse><circle cx="0" cy="0" r="3"></circle><circle cx="72" cy="0" r="3"></circle><circle cx="0" cy="72" r="3"></circle><circle cx="72" cy="72" r="3"></circle></g><circle cx="36" cy="36" r="2.5" fill="#b78e1a"></circle></pattern><radialGradient id="bgKawungFadeG" cx="58%" cy="56%" r="72%"><stop offset="0" stop-color="#000"></stop><stop offset=".38" stop-color="#2a2a2a"></stop><stop offset="1" stop-color="#fff"></stop></radialGradient><mask id="bgKawungMask"><rect width="1280" height="800" fill="url(#bgKawungFadeG)"></rect></mask></defs><rect width="1280" height="800" fill="url(#bgKawungKiosk)" opacity=".32" mask="url(#bgKawungMask)"></rect></svg></div>`;
  }

  const CARD = "rounded-2xl border border-line bg-white shadow-[0_12px_40px_-24px_rgba(15,5,44,0.28)]";

  function btn(opts) {
    const loading = Boolean(opts.loading);
    const disabled = Boolean(opts.disabled || loading);
    const icHtml = loading ? R.icon("spinner", "", "sm", true) : opts.icon ? R.icon(opts.icon) : "";
    const label = opts.label != null ? esc(opts.label) : "";
    const attrs = opts.attrs ? ` ${opts.attrs}` : "";
    return `<button type="button" class="${R.buttonClasses(opts.variant || "primary", opts.size || "md", opts.className || "")}"${disabled ? " disabled" : ""}${loading ? ' aria-busy="true"' : ""}${attrs}>${icHtml}${label}</button>`;
  }

  function formatClockWait(value) { return R.formatTime(value); }

  function mountPanel(session, appEl, onLogout) {
    const state = {
      counterId: session.counter_id == null ? "" : String(session.counter_id),
      serviceFilter: "",
      counters: [],
      dashboard: null,
      loading: true,
      refreshing: false,
      error: null,
      apiConnectionStatus: "connecting",
      actionLoading: null,
      actionMessage: null,
      actionError: null,
      localPaused: false,
      skipOpen: false,
      skipReason: "",
      skipReasonError: null,
      finishOpen: false,
      cancelInquiryOpen: false,
      cancelReason: "",
      cancelReasonError: null,
      services: [],
      crmStatus: null,
      crmChecking: false,
      socketStatus: "offline",
    };
    let destroyed = false;
    let tickTimer = null;
    let socketHandle = null;
    let socketChannel = null;
    let crmKey = null;

    appEl.innerHTML = `<main class="relative min-h-dvh overflow-x-hidden bg-[#f6f6ff] text-[#0f052c]" data-loket-main>${kioskBackground()}<header class="relative z-10 border-b border-purple-100/70 bg-white/90 backdrop-blur-xl"><div class="mx-auto flex min-h-[72px] max-w-[1440px] flex-wrap items-center justify-between gap-4 px-4 py-3 sm:px-6 lg:px-8"><div class="flex items-center gap-3"><img src="/logo-rei-2.webp?v=985a0628" alt="Logo Raja Emas Indonesia" width="40" height="40" class="h-10 w-10 shrink-0 object-contain"><span class="font-sans text-sm font-bold uppercase tracking-normal text-[#8f670c] sm:text-base">Raja Emas Indonesia</span></div><div class="flex items-center gap-3 sm:gap-4"><span data-conn-pill=""></span><span aria-hidden="true" class="hidden h-6 w-px bg-line sm:block"></span><span class="flex h-10 w-10 shrink-0 items-center justify-center rounded-full border border-brand/25 bg-transparent text-brand"><svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="12" cy="8" r="4"></circle><path d="M5 20a7 7 0 0 1 14 0"></path></svg></span><div class="hidden min-w-0 sm:block"><p class="truncate text-sm font-normal text-ink">${esc(session.name)}</p><p class="text-[10px] font-normal text-muted">${session.role === "admin" ? "Administrator" : "Customer service"}</p></div><button type="button" data-loket-logout="" class="inline-flex items-center gap-1.5 rounded-full px-3 py-1.5 text-sm font-normal text-brand transition hover:bg-brand-soft"><svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M14 8v-2a2 2 0 0 0 -2 -2h-7a2 2 0 0 0 -2 2v12a2 2 0 0 0 2 2h7a2 2 0 0 0 2 -2v-2"></path><path d="M9 12h12l-3 -3"></path><path d="M18 15l3 -3"></path></svg><span>Keluar</span></button></div></div></header><div class="relative z-[1] mx-auto max-w-[1440px] px-4 py-6 sm:px-6 sm:py-8 lg:px-8" data-loket-content=""></div></main>`;
    const mainEl = appEl.querySelector("[data-loket-main]");
    const contentEl = appEl.querySelector("[data-loket-content]");
    const pillEl = appEl.querySelector("[data-conn-pill]");

    const modalHost = document.createElement("div");
    modalHost.setAttribute("data-loket-modal-host", "");
    document.body.appendChild(modalHost);

    let renderedModalSig = null;
    let activeModalName = null;
    let modalPrevFocus = null;
    let modalPrevOverflow = "";

    function getActive() {
      return state.dashboard ? state.dashboard.active_ticket || null : null;
    }
    function activeStatusOf() {
      const active = getActive();
      return active ? active.status : undefined;
    }
    function isPausedNow() {
      return state.dashboard ? Boolean(state.dashboard.paused) : state.localPaused;
    }
    function connectionStatus() {
      if (state.socketStatus === "connected") return "realtime";
      if (state.apiConnectionStatus === "connected") return "polling";
      if (state.apiConnectionStatus === "offline") return "offline";
      return "connecting";
    }
    function updateConn() {
      const status = connectionStatus();
      let pill, dot, label;
      if (status === "realtime") { pill = "border-[#bbf7d0] bg-[#f0fdf4] text-[#166534]"; dot = "bg-[#16a34a]"; label = "Terhubung"; }
      else if (status === "polling" || status === "connecting") { pill = "border-amber-200 bg-amber-50 text-amber-800"; dot = "bg-amber-500"; label = status === "polling" ? "Terhubung (Polling)" : "Menghubungkan"; }
      else { pill = "border-line bg-white text-muted"; dot = "bg-slate-400"; label = "Offline"; }
      pillEl.className = `inline-flex h-8 items-center gap-1.5 rounded-full border px-3 text-xs font-medium ${pill}`;
      pillEl.innerHTML = `<span class="h-2 w-2 rounded-full ${dot}"></span>${label}`;
    }

    function renderControls() {
      const isPaused = isPausedNow();
      let counterControl = "";
      if (session.role === "admin") {
        const options = state.counters.map((c) => `<option value="${esc(c.id)}"${String(c.id) === state.counterId ? " selected" : ""}>${esc(c.name)}</option>`).join("");
        counterControl = `<div class="space-y-2"><label for="counter-select" class="flex items-center gap-1 text-sm font-extrabold text-ink">Counter<span class="text-xs font-semibold text-muted">(opsional)</span></label><select id="counter-select" aria-label="Pilih counter untuk administrator" class="form-control appearance-none bg-[length:16px] bg-[right_1rem_center] bg-no-repeat pr-10 min-w-[140px]"><option value=""${state.counterId === "" ? " selected" : ""}>Pilih counter</option>${options}</select></div>`;
      } else {
        counterControl = `<div class="min-w-[140px]"><p class="mb-1.5 text-xs font-bold text-muted">Counter</p><p class="flex min-h-11 items-center rounded-xl border border-line bg-white px-3 text-sm font-extrabold text-ink">${esc((state.dashboard && state.dashboard.counter.name) || "Counter Anda")}</p></div>`;
      }
      const serviceOptions = state.services.map((s) => `<option value="${esc(s.id)}"${String(s.id) === state.serviceFilter ? " selected" : ""}>${esc(s.code)} - ${esc(formatSentenceCase(s.name))}</option>`).join("");
      return `${counterControl}<div class="space-y-2"><label for="service-select" class="flex items-center gap-1 text-sm font-extrabold text-ink">Layanan<span class="text-xs font-semibold text-muted">(opsional)</span></label><select id="service-select" aria-label="Pilih layanan antrian" class="form-control appearance-none bg-[length:16px] bg-[right_1rem_center] bg-no-repeat pr-10 min-w-[180px]"><option value=""${state.serviceFilter === "" ? " selected" : ""}>Semua layanan</option>${serviceOptions}</select></div>${btn({ variant: "outline", size: "md", icon: "refresh", label: "Segarkan", loading: state.refreshing, className: "rounded-full border-brand/30 text-brand-dark", attrs: 'data-action="refresh"' })}${btn({ variant: isPaused ? "primary" : "outline", size: "md", label: isPaused ? "Lanjutkan" : "Jeda", loading: state.actionLoading === "pause", disabled: state.actionLoading === "pause", className: `rounded-full ${isPaused ? "bg-amber-600 text-white hover:bg-amber-700" : "border-amber-300 text-amber-800 hover:bg-amber-50"}`, attrs: 'data-action="toggle-pause"' })}`;
    }

    function renderActiveCard(active) {
      const dashboard = state.dashboard;
      const activeStatus = active ? active.status : undefined;
      const isPaused = isPausedNow();
      let chip;
      if (active) {
        if (activeStatus === "called") {
          chip = `<span class="inline-flex items-center gap-1.5 rounded-full border border-amber-300 bg-amber-50 px-3 py-1 text-xs font-medium text-amber-800">${R.icon("bell")}Dipanggil</span>`;
        } else if (activeStatus === "serving") {
          chip = `<span class="inline-flex items-center gap-1.5 rounded-full border border-brand bg-white px-3 py-1 text-xs font-medium text-brand">${R.icon("play")}Sedang dilayani</span>`;
        } else {
          chip = R.ticketBadgeHtml(active.status);
        }
      } else {
        chip = `<span class="inline-flex items-center gap-1.5 rounded-full border border-line bg-transparent px-3 py-1 text-xs font-medium text-muted"><svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="12" cy="12" r="9"></circle><path d="M12 7v5l3 3"></path></svg>Standby</span>`;
      }
      const header = `<div class="flex items-center justify-between gap-3 border-b border-line bg-white px-5 py-4 sm:px-6"><h2 class="text-base font-medium text-ink sm:text-lg">Tiket aktif</h2><div class="flex items-center gap-2">${chip}</div></div>`;
      if (!active) {
        const waitingCount = (dashboard.waiting || []).length;
        const idleBtn = !isPaused
          ? btn({ variant: "primary", size: "lg", icon: "megaphone", label: "Panggil berikutnya", loading: state.actionLoading === "call-next", disabled: waitingCount === 0 || state.actionLoading !== null, className: "mt-6 min-w-64 rounded-full", attrs: 'data-action="call-next"' })
          : `<p class="mt-6 rounded-full border border-amber-200 bg-amber-50 px-5 py-2.5 text-sm font-medium text-amber-800">Counter sedang dijeda. Klik Lanjutkan untuk memanggil antrian.</p>`;
        return `<section class="${CARD} min-h-[550px] overflow-hidden">${header}<div class="flex min-h-[490px] flex-col items-center justify-center px-6 py-12 text-center"><img src="/loket-ticket.webp" alt="" aria-hidden="true" class="mb-8 h-24 w-auto object-contain drop-shadow-[0_10px_20px_rgba(150,110,14,0.22)]"><h3 class="text-lg font-semibold text-ink sm:text-xl">${waitingCount ? "Siap memanggil antrian" : "Belum ada antrian"}</h3><p class="mt-1 text-sm text-muted">${waitingCount ? `Panggil nomor berikutnya ke ${esc(dashboard.counter.name)}.` : "Panggilan dapat dilakukan setelah ada tiket aktif."}</p>${idleBtn}</div></section>`;
      }
      const customerName = active.customer_name || "Umum";
      const queuedTime = R.formatTime(active.queued_at);
      const thirdLabel = activeStatus === "serving" ? "Durasi layanan" : "Total panggilan";
      let thirdValue;
      let thirdAttr = "";
      if (activeStatus === "serving") {
        const start = active.started_at || active.queued_at;
        const initial = formatRunningTimer(start, Date.now());
        thirdValue = `<span data-running-timer="${esc(start)}">${esc(initial)}</span>`;
        thirdAttr = ` data-timer-wrap=""`;
      } else {
        thirdValue = `${esc(active.call_count)} kali`;
      }
      const body = `<div class="bg-transparent px-6 py-8 text-center sm:py-10"><p class="text-xs font-medium normal-case tracking-normal text-muted">Nomor antrian</p><p class="mt-1 text-7xl font-black tracking-tight text-brand sm:text-8xl">${esc(active.ticket_code)}</p><span class="mt-3 inline-flex items-center gap-1.5 rounded-full border border-amber-200 bg-amber-50 px-3 py-1 text-xs font-medium text-amber-900">${R.icon("ticket")}${esc(formatSentenceCase(active.service.name))}</span></div><div class="mx-5 grid divide-y divide-line border-y border-line bg-white sm:mx-6 sm:grid-cols-3 sm:divide-x sm:divide-y-0"><div class="px-4 py-4 text-center"><p class="text-[11px] font-medium text-muted">Nama pelanggan</p><p class="mt-1 truncate text-sm font-normal text-ink tabular-nums" title="${esc(customerName)}">${esc(customerName)}</p></div><div class="px-4 py-4 text-center"><p class="text-[11px] font-medium text-muted">Waktu ambil antrian</p><p class="mt-1 truncate text-sm font-normal text-ink tabular-nums" title="${esc(queuedTime)}">${esc(queuedTime)}</p></div><div class="px-4 py-4 text-center"><p class="text-[11px] font-medium text-muted">${thirdLabel}</p><p class="mt-1 truncate text-sm font-normal text-ink tabular-nums"${thirdAttr} title="${activeStatus === "serving" ? esc(formatRunningTimer(active.started_at || active.queued_at, Date.now())) : esc(`${active.call_count} kali`)}">${thirdValue}</p></div></div>`;
      let actionArea = "";
      if (activeStatus === "called") {
        const maxRecallReached = (active.call_count || 0) >= 3;
        const recall = !isPaused
          ? btn({ variant: "outline", size: "lg", icon: "bell", label: maxRecallReached ? "Maks. 3x panggilan" : "Panggil ulang", loading: state.actionLoading === "recall", disabled: maxRecallReached || state.actionLoading !== null, className: "rounded-full border-brand bg-white text-brand hover:bg-brand-soft", attrs: 'data-action="recall"' })
          : "";
        const start = btn({ variant: "primary", size: "lg", icon: "play", label: "Mulai layanan", loading: state.actionLoading === "start", disabled: state.actionLoading !== null, className: "rounded-full", attrs: 'data-action="start"' });
        actionArea = `<div class="grid gap-2.5${!isPaused ? " sm:grid-cols-2" : ""}">${recall}${start}</div><button type="button" data-action="open-skip"${state.actionLoading !== null ? " disabled" : ""} class="mt-3 inline-flex w-full items-center justify-center gap-1.5 rounded-full py-2 text-sm font-medium text-red-600 transition hover:bg-red-50 disabled:opacity-50"><svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M7 7l5 5l-5 5"></path><path d="M13 7l5 5l-5 5"></path></svg><span>Lewati nomor ini</span></button>`;
      } else {
        const isPriceInquiry = Boolean(active.service && active.service.name && active.service.name.toLowerCase().includes("tanya harga"));
        if (isPriceInquiry) {
          const checkBtn = btn({ variant: "outline", size: "lg", icon: "refresh", label: "Cek status CS/XRF", loading: state.crmChecking, disabled: state.actionLoading !== null, className: "w-full rounded-full", attrs: 'data-action="crm-check"' });
          const finishBtn = btn({ variant: "primary", size: "lg", icon: "circleCheck", label: "Hanya tanya harga", loading: state.actionLoading === "finish", disabled: state.actionLoading !== null, className: "w-full rounded-full", attrs: 'data-action="finish-price"' });
          actionArea = `<div class="grid gap-2.5 sm:grid-cols-2">${checkBtn}${finishBtn}</div>`;
        } else {
          const checkBtn = btn({ variant: "primary", size: "lg", icon: "refresh", label: "Cek status CS/XRF", loading: state.crmChecking, disabled: state.actionLoading !== null, className: "w-full rounded-full", attrs: 'data-action="crm-check"' });
          actionArea = `<div class="grid gap-2.5">${checkBtn}</div>`;
        }
      }
      if (activeStatus === "serving") {
        const msg = (state.crmStatus && state.crmStatus.message) || "Antrian akan selesai otomatis setelah CS menekan 'Tutup & pelanggan berikutnya' di monitor-cs.";
        actionArea += `<button type="button" data-action="open-cancel"${state.actionLoading !== null ? " disabled" : ""} class="mt-3 inline-flex w-full items-center justify-center gap-1.5 rounded-full border border-red-200 bg-red-50/70 py-2.5 text-sm font-semibold text-red-700 transition hover:bg-red-100 disabled:opacity-50">${R.icon("xmark")}<span>Customer tidak jadi / Batalkan</span></button>${R.alertHtml("info", "Menunggu proses CS / XRF selesai", esc(msg), "mt-3")}`;
      }
      return `<section class="${CARD} min-h-[550px] overflow-hidden">${header}${body}<div class="p-5 sm:p-6">${actionArea}</div></section>`;
    }

    function renderWaitingCard() {
      const dashboard = state.dashboard;
      const waiting = dashboard.waiting || [];
      let body;
      if (waiting.length) {
        const rows = waiting.map((ticket, index) => {
          const t = R.formatTime(ticket.queued_at);
          return `<li class="flex items-center gap-3 px-4 py-4 sm:px-5 ${index === 0 ? "bg-brand-soft/70" : "bg-white"}"><span class="flex h-8 w-8 shrink-0 items-center justify-center rounded-full bg-white text-xs font-bold text-muted shadow-sm">${index + 1}</span><div class="min-w-0 flex-1"><div class="flex items-center gap-2"><p class="font-black text-ink">${esc(ticket.ticket_code)}</p>${index === 0 ? `<span class="rounded-full bg-brand px-2.5 py-0.5 text-[10px] font-medium text-white">Berikutnya</span>` : ""}${ticket.call_count > 0 ? R.icon("rotateLeft", "text-amber-500", "sm", false, "Telah dipanggil sebelumnya") : ""}</div><p class="truncate text-xs font-normal text-muted">${esc(ticket.customer_name || "Pelanggan umum")} · ${esc(formatSentenceCase(ticket.service.name))}</p></div><div class="shrink-0 text-right"><p class="text-xs font-semibold text-ink">${esc(t)}</p><p class="mt-0.5 text-[10px] text-muted"><span data-elapsed-at="${esc(ticket.queued_at)}">${esc(R.elapsedMinutes(ticket.queued_at))}</span> menit lalu</p></div></li>`;
        }).join("");
        body = `<ol class="max-h-[620px] divide-y divide-line overflow-y-auto">${rows}</ol>`;
      } else {
        body = R.emptyStateHtml("users", "Semua pelanggan sudah terlayani", "Saat ini tidak ada antrian yang menunggu.");
      }
      return `<section class="${CARD} overflow-hidden"><div class="flex items-center justify-between border-b border-line bg-white px-5 py-4"><h2 class="font-medium text-ink">Daftar tunggu</h2><span class="rounded-full bg-brand-soft px-3 py-1.5 text-xs font-semibold text-brand">${waiting.length} tiket</span></div>${body}</section>`;
    }

    function renderContent() {
      if (destroyed) return;
      const activeEl = document.activeElement;
      const focusId = activeEl && contentEl.contains(activeEl) ? activeEl.id : "";
      const dashboard = state.dashboard;
      const showCounterEmpty = session.role === "admin" && !state.counterId;
      const alertHtml = (state.actionMessage ? R.alertHtml("success", "Berhasil", esc(state.actionMessage), "mb-4") : "") + (state.actionError ? R.alertHtml("danger", null, esc(state.actionError), "mb-4") : "");
      let mainHtml = "";
      if (showCounterEmpty) {
        mainHtml = `<section class="${CARD} p-6">${R.emptyStateHtml("desktop", "Pilih counter terlebih dahulu", "Administrator dapat memilih counter aktif untuk membuka meja layanan.")}</section>`;
      } else if (state.loading) {
        mainHtml = `<section class="${CARD}">${R.loadingStateHtml("Memuat data counter...")}</section>`;
      } else if (state.error) {
        mainHtml = `<section class="${CARD} p-6">${R.errorStateHtml(state.error, 'data-action="retry"')}</section>`;
      } else if (dashboard) {
        const active = getActive();
        mainHtml = `<div class="grid items-stretch gap-5 xl:grid-cols-[minmax(0,1fr)_375px]">${renderActiveCard(active)}${renderWaitingCard()}</div>`;
      }
      const branchName = session.branch && session.branch.name;
      const heading = `<div class="mb-6 flex flex-col justify-between gap-5 lg:flex-row lg:items-end"><div><div class="flex flex-wrap items-center gap-2.5"><h1 class="text-2xl font-semibold tracking-tight text-brand-dark sm:text-3xl">${esc((dashboard && dashboard.counter.name) || "Counter Anda")}</h1>${dashboard && dashboard.paused ? `<span class="inline-flex items-center gap-1.5 rounded-full border border-amber-300 bg-amber-50 px-3 py-1 text-xs font-medium text-amber-800">Sedang Jeda</span>` : ""}</div><div class="mt-1.5 flex flex-wrap items-center gap-x-4 gap-y-1 text-sm font-normal text-muted"><p class="flex items-center gap-2"><svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" class="shrink-0 text-gold-dark" aria-hidden="true"><path d="M12 21s-6-5.686-6-10a6 6 0 1 1 12 0c0 4.314-6 10-6 10z"></path><circle cx="12" cy="11" r="2.5"></circle></svg>${esc(formatLocationEnDash(branchName))}</p>${dashboard && dashboard.monitor_cs_staff_name ? `<p class="inline-flex items-center gap-1.5 text-xs font-medium text-brand-dark"><span class="h-1.5 w-1.5 rounded-full bg-emerald-500" aria-hidden="true"></span>CS Monitor: ${esc(dashboard.monitor_cs_staff_name)}</p>` : ""}</div></div><div class="grid items-end gap-3 sm:grid-cols-2 lg:flex lg:flex-wrap">${renderControls()}</div></div>`;
      contentEl.innerHTML = `${heading}${alertHtml}${mainHtml}<p class="mt-6 text-center text-[11px] font-semibold text-muted">Daftar antrean diperbarui secara otomatis.</p>`;
      if (focusId) {
        const el = contentEl.querySelector(`#${CSS.escape(focusId)}`);
        if (el) { try { el.focus(); } catch {} }
      }
      updateConn();
    }

    function tick() {
      if (destroyed) return;
      const active = getActive();
      const servingEl = contentEl.querySelector("[data-running-timer]");
      if (servingEl && active && active.status === "serving") {
        const start = active.started_at || active.queued_at;
        const value = formatRunningTimer(start, Date.now());
        servingEl.textContent = value;
        const wrap = servingEl.closest("[data-timer-wrap]");
        if (wrap) wrap.setAttribute("title", value);
      }
      contentEl.querySelectorAll("[data-elapsed-at]").forEach((el) => {
        el.textContent = R.elapsedMinutes(el.getAttribute("data-elapsed-at"));
      });
    }

    // ---- modal rendering ----
    function currentModalName() {
      if (state.skipOpen) return "skip";
      if (state.finishOpen) return "finish";
      if (state.cancelInquiryOpen) return "cancel";
      return null;
    }
    function modalShell(name, title, description, hideCloseButton, hideHeaderDivider, children) {
      const desc = description ? `<p id="loket-modal-desc" class="mt-1 text-sm leading-relaxed text-muted">${esc(description)}</p>` : "";
      const close = hideCloseButton ? "" : btn({ variant: "ghost", size: "icon", icon: "xmark", className: "-mr-2 -mt-1 shrink-0", attrs: 'data-modal-close aria-label="Tutup dialog"' });
      return `<div class="fixed inset-0 z-[100] flex items-end justify-center bg-navy/60 p-0 backdrop-blur-sm sm:items-center sm:p-4" data-modal-overlay=""><div role="dialog" aria-modal="true" aria-labelledby="loket-modal-title"${desc ? ' aria-describedby="loket-modal-desc"' : ""} class="max-h-[92dvh] w-full overflow-y-auto rounded-t-3xl bg-white shadow-2xl sm:rounded-2xl max-w-md"><div class="flex items-start justify-between gap-4 px-6 py-5${hideHeaderDivider ? "" : " border-b border-line"}"><div><h2 id="loket-modal-title" class="text-lg font-black text-ink">${esc(title)}</h2>${desc}</div>${close}</div><div class="px-6 py-5">${children}</div></div></div>`;
    }
    function buildModal(name) {
      const active = getActive();
      const code = active ? active.ticket_code : "";
      if (name === "skip") {
        const children = `<div class="space-y-4"><div class="flex items-center gap-2 text-red-600"><svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 9v4"></path><path d="M10.363 3.591l-8.106 13.534a1.914 1.914 0 0 0 1.636 2.871h16.214a1.914 1.914 0 0 0 1.636 -2.87l-8.106 -13.536a1.914 1.914 0 0 0 -3.274 0z"></path><path d="M12 16h.01"></path></svg><span class="text-xs font-medium">Tindakan ini akan melewati nomor aktif</span></div><div class="space-y-2"><label for="skip-reason" class="flex items-center gap-1 text-sm font-extrabold text-ink">Keterangan<span class="text-red-500" aria-hidden="true">*</span></label><textarea id="skip-reason" maxlength="500" placeholder="Contoh: Customer tidak ada di tempat setelah dipanggil" class="form-control min-h-24 resize-y" data-modal-input="skip">${esc(state.skipReason)}</textarea></div><div data-modal-error="skip"></div><div class="grid grid-cols-2 gap-2.5">${btn({ variant: "outline", label: "Lewati nomor", loading: state.actionLoading === "skip", disabled: state.actionLoading !== null, className: "w-full rounded-full border-red-500 text-red-600 hover:bg-red-50", attrs: 'data-action="modal-skip-submit"' })}${btn({ variant: "primary", label: "Batalkan", disabled: state.actionLoading !== null, className: "w-full rounded-full", attrs: 'data-modal-close' })}</div></div>`;
        return modalShell("skip", `Lewati nomor ${code}?`, "Masukkan keterangan alasan melewati nomor. Tiket yang dilewati tidak akan dipanggil ulang secara otomatis.", true, true, children);
      }
      if (name === "finish") {
        const children = `<div class="grid grid-cols-2 gap-2.5">${btn({ variant: "outline", label: "Batalkan", disabled: state.actionLoading !== null, className: "w-full rounded-full", attrs: 'data-modal-close' })}${btn({ variant: "primary", icon: "circleCheck", label: "Selesaikan layanan", loading: state.actionLoading === "finish", disabled: state.actionLoading !== null, className: "w-full rounded-full", attrs: 'data-action="modal-finish-confirm"' })}</div>`;
        return modalShell("finish", `Selesaikan layanan ${code}?`, `Pelayanan untuk nomor ${code} akan dicatat selesai dan pelanggan masih dapat melihat ringkasan status selama beberapa menit.`, true, true, children);
      }
      const children = `<div class="space-y-4"><div class="space-y-2"><label for="loket-cancel-reason" class="flex items-center gap-1 text-sm font-extrabold text-ink">Alasan / keterangan tidak jadi<span class="text-red-500" aria-hidden="true">*</span></label><textarea id="loket-cancel-reason" rows="3" maxlength="500" placeholder="Contoh: Harga belum cocok, hanya tanya harga, atau customer batal transaksi" class="form-control min-h-24 resize-y" data-modal-input="cancel">${esc(state.cancelReason)}</textarea></div><div data-modal-error="cancel"></div><div class="grid grid-cols-2 gap-2.5">${btn({ variant: "outline", label: "Kembali", disabled: state.actionLoading !== null, className: "w-full rounded-full", attrs: 'data-modal-close' })}${btn({ variant: "danger", icon: "xmark", label: "Ya, Batalkan", loading: state.actionLoading === "cancel-service", disabled: state.actionLoading !== null, className: "w-full rounded-full", attrs: 'data-action="modal-cancel-submit"' })}</div></div>`;
      return modalShell("cancel", `Customer tidak jadi (${code})?`, "Catat alasan atau keterangan kenapa customer tidak jadi bertransaksi. Antrian akan dibatalkan, dihapus dari Monitor CS, dan tetap tercatat di Admin & Superadmin.", false, false, children);
    }
    function updateModalErrors() {
      const skipBox = modalHost.querySelector('[data-modal-error="skip"]');
      if (skipBox) skipBox.innerHTML = state.skipReasonError ? R.alertHtml("danger", null, esc(state.skipReasonError)) : "";
      const cancelBox = modalHost.querySelector('[data-modal-error="cancel"]');
      if (cancelBox) cancelBox.innerHTML = state.cancelReasonError ? R.alertHtml("danger", null, esc(state.cancelReasonError)) : "";
    }
    function focusFirstInModal() {
      const panel = modalHost.querySelector('[role="dialog"]');
      if (!panel) return;
      const first = panel.querySelector('button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), a[href], [tabindex]:not([tabindex="-1"])');
      if (first) { try { first.focus(); } catch {} }
    }
    function syncModal() {
      const name = currentModalName();
      const sig = name ? `${name}|${state.actionLoading || ""}` : null;
      if (sig === renderedModalSig) { updateModalErrors(); return; }
      const wasOpen = renderedModalSig !== null;
      if (!name) {
        modalHost.innerHTML = "";
        renderedModalSig = null;
        activeModalName = null;
        if (wasOpen) {
          document.body.style.overflow = modalPrevOverflow;
          const pf = modalPrevFocus;
          modalPrevFocus = null;
          if (pf && typeof pf.focus === "function") { try { pf.focus(); } catch {} }
        }
        return;
      }
      const switching = activeModalName !== name;
      if (!wasOpen) {
        modalPrevFocus = document.activeElement;
        modalPrevOverflow = document.body.style.overflow;
        document.body.style.overflow = "hidden";
      } else {
        const currentFocus = document.activeElement;
        if (currentFocus && currentFocus.id) modalHost.setAttribute("data-restore-focus", currentFocus.id);
      }
      modalHost.innerHTML = buildModal(name);
      renderedModalSig = sig;
      activeModalName = name;
      updateModalErrors();
      const restoreId = modalHost.getAttribute("data-restore-focus");
      if (restoreId) {
        modalHost.removeAttribute("data-restore-focus");
        const el = modalHost.querySelector(`#${CSS.escape(restoreId)}`);
        if (el) { try { el.focus(); } catch {} }
      } else if (!wasOpen || switching) {
        focusFirstInModal();
      }
    }
    function closeModalFor(name) {
      if (state.actionLoading) return;
      if (name === "skip") { state.skipOpen = false; }
      else if (name === "finish") { state.finishOpen = false; }
      else if (name === "cancel") { state.cancelInquiryOpen = false; state.cancelReasonError = null; }
      syncModal();
    }
    function onModalKeyDown(event) {
      if (!activeModalName) return;
      if (event.key === "Escape") { closeModalFor(activeModalName); return; }
      if (event.key !== "Tab") return;
      const panel = modalHost.querySelector('[role="dialog"]');
      if (!panel) return;
      const elements = Array.from(panel.querySelectorAll('button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), a[href], [tabindex]:not([tabindex="-1"])'));
      if (!elements.length) return;
      const first = elements[0];
      const last = elements[elements.length - 1];
      if (event.shiftKey && document.activeElement === first) { event.preventDefault(); last.focus(); }
      else if (!event.shiftKey && document.activeElement === last) { event.preventDefault(); first.focus(); }
    }
    document.addEventListener("keydown", onModalKeyDown);

    modalHost.addEventListener("mousedown", (event) => {
      if (event.target === event.currentTarget || event.target.hasAttribute("data-modal-overlay")) {
        if (activeModalName) closeModalFor(activeModalName);
      }
    });
    modalHost.addEventListener("click", (event) => {
      const closeEl = event.target.closest("[data-modal-close]");
      if (closeEl) { if (activeModalName) closeModalFor(activeModalName); return; }
      const actionEl = event.target.closest("[data-action]");
      if (!actionEl) return;
      const action = actionEl.getAttribute("data-action");
      const active = getActive();
      if (action === "modal-skip-submit") {
        const reason = state.skipReason.trim();
        if (!reason) { state.skipReasonError = "Keterangan wajib diisi sebelum melewati tiket."; updateModalErrors(); return; }
        if (active) void runAction("skip", active.id, { reason });
      } else if (action === "modal-finish-confirm") {
        if (active) void runAction("finish", active.id);
      } else if (action === "modal-cancel-submit") {
        const reason = state.cancelReason.trim();
        if (!reason) { state.cancelReasonError = "Alasan atau keterangan tidak jadi wajib diisi."; updateModalErrors(); return; }
        if (active) void runAction("cancel-service", active.id, { reason });
      }
    });
    modalHost.addEventListener("input", (event) => {
      const input = event.target.closest("[data-modal-input]");
      if (!input) return;
      const which = input.getAttribute("data-modal-input");
      if (which === "skip") {
        state.skipReason = input.value;
        if (state.skipReasonError) { state.skipReasonError = null; updateModalErrors(); }
      } else if (which === "cancel") {
        state.cancelReason = input.value;
        if (state.cancelReasonError) { state.cancelReasonError = null; updateModalErrors(); }
      }
    });

    // ---- data loading ----
    function syncCrmForActive() {
      if (destroyed) return;
      const active = getActive();
      const status = active ? active.status : undefined;
      const key = `${state.counterId}|${state.serviceFilter}`;
      if (status !== "serving" || !active || !active.id) {
        if (state.crmStatus !== null) { state.crmStatus = null; renderContent(); }
        return;
      }
      const activeKey = `${active.id}|${status}|${key}`;
      if (activeKey === crmKey) return;
      crmKey = activeKey;
      void checkCrmStatus(active.id);
    }
    function onCrmStateResetIfNotServing() {
      const active = getActive();
      if (!active || active.status !== "serving") {
        if (state.crmStatus !== null) state.crmStatus = null;
        crmKey = null;
      }
    }

    async function loadDashboard(background = false) {
      if (destroyed) return;
      if (background) state.refreshing = true; else state.loading = true;
      state.error = null;
      renderContent();
      try {
        const result = await R.api.counterMine(
          session.role === "admin" && state.counterId ? state.counterId : undefined,
          state.serviceFilter || undefined,
          !state.serviceFilter,
        );
        if (destroyed) return;
        state.dashboard = result;
        state.localPaused = Boolean(result.paused);
        state.apiConnectionStatus = "connected";
        if (session.role === "admin") state.counterId = String(result.counter.id);
        syncSocket();
        onCrmStateResetIfNotServing();
      } catch (loadError) {
        if (destroyed) return;
        state.error = loadError;
        state.apiConnectionStatus = "offline";
      } finally {
        if (!destroyed) {
          state.loading = false;
          state.refreshing = false;
          renderContent();
          syncCrmForActive();
        }
      }
    }

    function syncSocket() {
      if (destroyed) return;
      const nextChannel = state.dashboard && state.dashboard.counter ? `counter.${state.dashboard.counter.id}` : null;
      if (nextChannel === socketChannel) return;
      if (socketHandle) { socketHandle.close(); socketHandle = null; }
      socketChannel = nextChannel;
      if (!nextChannel) {
        state.socketStatus = "offline";
        updateConn();
        return;
      }
      state.socketStatus = "connecting";
      updateConn();
      const channel = nextChannel;
      const onIncoming = (message) => {
        if (destroyed) return;
        if (!["connected", "pong"].includes(message.event)) {
          void loadDashboard(true);
          const active = getActive();
          if (active && active.status === "serving") void checkCrmStatus(active.id);
        }
      };
      const fallback = () => {
        if (destroyed) return;
        void loadDashboard(true);
        const active = getActive();
        if (active && active.status === "serving") void checkCrmStatus(active.id);
      };
      socketHandle = R.useQueueSocket(channel, onIncoming, {
        getToken: () => R.api.realtimeTicket(channel).then((result) => result.ticket),
        pollInterval: 8000,
        fallback,
        onStatus: (s) => {
          if (destroyed) return;
          state.socketStatus = s;
          updateConn();
        },
      });
    }

    async function checkCrmStatus(ticketId, manual = false) {
      if (destroyed) return;
      if (manual) { state.crmChecking = true; renderContent(); }
      try {
        const res = await R.api.counterTicketCrmStatus(ticketId, manual);
        if (destroyed) return;
        state.crmStatus = res;
        renderContent();
        if (manual) await loadDashboard(true);
      } catch (err) {
        if (destroyed) return;
        if (manual) await loadDashboard(true);
      } finally {
        if (!destroyed) {
          if (manual) {
            state.crmChecking = false;
            renderContent();
          }
        }
      }
    }

    async function runAction(action, ticketId, body) {
      if (!state.dashboard || action === "pause") return;
      state.actionLoading = action;
      state.actionError = null;
      state.actionMessage = null;
      renderContent();
      syncModal();
      try {
        let result;
        if (action === "call-next") result = await R.api.callNext(state.dashboard.counter.id, state.serviceFilter || undefined, !state.serviceFilter);
        else if (ticketId != null) result = await R.api.ticketAction(ticketId, action, body);
        else return;
        if (destroyed) return;
        if ((action === "call-next" || action === "recall") && result.ticket && result.ticket.ticket_code) {
          state.actionMessage = `Nomor ${result.ticket.ticket_code} dipanggil ke ${state.dashboard.counter.name}`;
        } else {
          state.actionMessage = result.message != null ? result.message : "Status antrian berhasil diperbarui.";
        }
        state.skipOpen = false;
        state.finishOpen = false;
        state.cancelInquiryOpen = false;
        state.cancelReason = "";
        state.cancelReasonError = null;
        syncModal();
        await loadDashboard(true);
      } catch (failure) {
        if (destroyed) return;
        state.actionError = R.errorMessage(failure);
      } finally {
        if (!destroyed) {
          state.actionLoading = null;
          renderContent();
          syncModal();
        }
      }
    }

    async function togglePause() {
      if (destroyed) return;
      const isPaused = isPausedNow();
      const targetCounterId = (state.dashboard && state.dashboard.counter.id) || state.counterId || session.counter_id || undefined;
      const nextPaused = !isPaused;
      state.localPaused = nextPaused;
      if (state.dashboard) state.dashboard.paused = nextPaused;
      state.actionError = null;
      state.actionMessage = null;
      renderContent();
      if (!targetCounterId) {
        state.actionMessage = nextPaused ? "Counter dijeda sementara." : "Counter aktif kembali.";
        renderContent();
        return;
      }
      state.actionLoading = "pause";
      renderContent();
      try {
        const result = await R.api.pauseCounter(targetCounterId, nextPaused);
        if (destroyed) return;
        state.localPaused = result.paused;
        if (state.dashboard) state.dashboard.paused = result.paused;
        state.actionMessage = result.message;
      } catch (failure) {
        if (destroyed) return;
        state.actionError = R.errorMessage(failure);
      } finally {
        if (!destroyed) {
          state.actionLoading = null;
          renderContent();
        }
      }
    }

    // ---- delegated events on main ----
    mainEl.addEventListener("click", (event) => {
      const logout = event.target.closest("[data-loket-logout]");
      if (logout) { onLogout(); return; }
      const actionEl = event.target.closest("[data-action]");
      if (!actionEl) return;
      const action = actionEl.getAttribute("data-action");
      const active = getActive();
      if (action === "refresh") { void loadDashboard(true); }
      else if (action === "retry") { void loadDashboard(); }
      else if (action === "toggle-pause") { void togglePause(); }
      else if (action === "call-next") { void runAction("call-next"); }
      else if (action === "recall" && active) { void runAction("recall", active.id); }
      else if (action === "start" && active) { void runAction("start", active.id); }
      else if (action === "crm-check" && active) { void checkCrmStatus(active.id, true); }
      else if (action === "finish-price" && active) { void runAction("finish", active.id, { transaction_outcome: "no_transaction" }); }
      else if (action === "open-skip") {
        state.skipReason = "";
        state.skipReasonError = null;
        state.skipOpen = true;
        syncModal();
      } else if (action === "open-cancel") {
        state.cancelReason = "";
        state.cancelReasonError = null;
        state.cancelInquiryOpen = true;
        syncModal();
      }
    });
    mainEl.addEventListener("change", (event) => {
      if (event.target.id === "counter-select") {
        const value = event.target.value;
        state.counterId = value;
        state.dashboard = null;
        syncSocket();
        onCrmStateResetIfNotServing();
        renderContent();
        if (session.role !== "admin" || state.counterId) void loadDashboard();
      } else if (event.target.id === "service-select") {
        state.serviceFilter = event.target.value;
        state.dashboard = null;
        syncSocket();
        onCrmStateResetIfNotServing();
        renderContent();
        if (session.role !== "admin" || state.counterId) void loadDashboard();
      }
    });

    // ---- effects ----
    renderContent();
    updateConn();
    if (session.role === "admin") {
      R.api.adminCounters().then((items) => {
        if (destroyed) return;
        const list = Array.isArray(items) ? items : [];
        state.counters = list.filter((counter) => counter.active);
        if (!state.counterId) {
          const firstActive = list.find((counter) => counter.active);
          state.counterId = firstActive ? String(firstActive.id) : "";
          if (state.counterId) void loadDashboard();
        }
        renderContent();
      }).catch(() => {
        if (destroyed) return;
        state.counters = [];
        renderContent();
      });
    }
    R.api.display(session.branch ? session.branch.code : undefined).then((display) => {
      if (destroyed) return;
      state.services = ((display && display.services) || []).filter((service) => service.active);
      renderContent();
    }).catch(() => {
      if (destroyed) return;
      state.services = [];
      renderContent();
    });
    if (session.role !== "admin" || state.counterId) void loadDashboard();
    tickTimer = setInterval(() => tick(), 1000);

    return {
      destroy() {
        destroyed = true;
        if (tickTimer) clearInterval(tickTimer);
        if (socketHandle) { socketHandle.close(); socketHandle = null; }
        document.removeEventListener("keydown", onModalKeyDown);
        if (activeModalName) {
          document.body.style.overflow = modalPrevOverflow;
          activeModalName = null;
        }
        modalHost.remove();
        mainEl.removeEventListener("click", () => {});
      },
    };
  }

  document.addEventListener("DOMContentLoaded", () => {
    const root = document.querySelector("[data-loket-root]");
    if (!root) return;
    const checkingEl = root.querySelector("[data-loket-checking]");
    const loginWrap = root.querySelector("[data-loket-login]");
    const appEl = root.querySelector("[data-loket-app]");
    let session = null;
    let token = null;
    let panel = null;
    let login = null;

    function hideAll() {
      if (checkingEl) checkingEl.classList.add("hidden");
      if (loginWrap) loginWrap.classList.add("hidden");
      appEl.classList.add("hidden");
    }
    function showLogin() {
      hideAll();
      if (loginWrap) loginWrap.classList.remove("hidden");
      if (!login) {
        const screen = root.querySelector("[data-login-screen]");
        login = R.initLogin(screen, {
          mode: "counter",
          authMethod: "monitor_cs",
          showTabs: false,
          onSuccess(accessToken, user) {
            R.setAccessToken(accessToken);
            R.setStoredUser(user);
            token = accessToken;
            session = user;
            showPanel();
          },
        });
      } else {
        const screen = root.querySelector("[data-login-screen]");
        const email = screen && screen.querySelector("[data-login-email]");
        const password = screen && screen.querySelector("[data-login-password]");
        if (email) email.value = "";
        if (password) password.value = "";
        R.showLoginError(screen, null);
      }
    }
    function showPanel() {
      hideAll();
      appEl.classList.remove("hidden");
      if (panel) { panel.destroy(); panel = null; }
      panel = mountPanel(session, appEl, logout);
    }
    function logout() {
      if (panel) { panel.destroy(); panel = null; }
      appEl.innerHTML = "";
      R.clearAccessToken();
      session = null;
      token = null;
      showLogin();
    }
    window.addEventListener("antrian:auth-expired", logout);

    const storedToken = R.getAccessToken();
    if (!storedToken) { showLogin(); return; }
    token = storedToken;
    R.api.me().then((user) => {
      if (!user.active) throw new Error("Akun Anda tidak aktif. Hubungi administrator.");
      R.setStoredUser(user);
      session = user;
    }).catch(() => {
      R.clearAccessToken();
      session = null;
      token = null;
    }).finally(() => {
      if (session && token) showPanel();
      else showLogin();
    });
  });
})();
