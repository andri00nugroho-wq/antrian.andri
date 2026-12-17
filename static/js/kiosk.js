(function () {
  const R = window.REI;
  const glass = "rounded-3xl border border-white/85 bg-white/65 backdrop-blur-2xl shadow-[0_12px_40px_rgba(15,5,44,0.06),inset_0_1px_0_rgba(255,255,255,0.9)]";
  const esc = (v) => R.escapeHtml(v == null ? "" : String(v));

  function kioskBackground() {
    return `<div aria-hidden="true" class="pointer-events-none fixed inset-0 overflow-hidden"><div class="absolute -left-56 -top-96 h-[820px] w-[820px] rounded-full" style="background: radial-gradient(circle, rgba(146,128,238,0.22) 0%, rgba(146,128,238,0.08) 40%, rgba(146,128,238,0) 70%)"></div><div class="absolute -bottom-80 -right-60 h-[860px] w-[860px] rounded-full" style="background: radial-gradient(circle, rgba(225,193,98,0.24) 0%, rgba(225,193,98,0.08) 40%, rgba(225,193,98,0) 70%)"></div><svg class="h-full w-full" viewBox="0 0 1280 800" preserveAspectRatio="xMidYMid slice"><defs><pattern id="bgKawungKiosk" width="72" height="72" patternUnits="userSpaceOnUse"><g fill="none" stroke="#b78e1a" stroke-width="1.2"><ellipse cx="36" cy="17" rx="8" ry="14"></ellipse><ellipse cx="36" cy="55" rx="8" ry="14"></ellipse><ellipse cx="17" cy="36" rx="14" ry="8"></ellipse><ellipse cx="55" cy="36" rx="14" ry="8"></ellipse><circle cx="0" cy="0" r="3"></circle><circle cx="72" cy="0" r="3"></circle><circle cx="0" cy="72" r="3"></circle><circle cx="72" cy="72" r="3"></circle></g><circle cx="36" cy="36" r="2.5" fill="#b78e1a"></circle></pattern><radialGradient id="bgKawungFadeG" cx="58%" cy="56%" r="72%"><stop offset="0" stop-color="#000"></stop><stop offset=".38" stop-color="#2a2a2a"></stop><stop offset="1" stop-color="#fff"></stop></radialGradient><mask id="bgKawungMask"><rect width="1280" height="800" fill="url(#bgKawungFadeG)"></rect></mask></defs><rect width="1280" height="800" fill="url(#bgKawungKiosk)" opacity=".32" mask="url(#bgKawungMask)"></rect></svg></div>`;
  }
  function displayBrand() {
    return `<div class="inline-flex min-w-0 items-center gap-2.5"><img src="/logo-rei-2.webp?v=985a0628" alt="" width="48" height="48" sizes="48px" class="h-10 w-10 shrink-0 object-contain sm:h-11 sm:w-11"><span class="whitespace-nowrap text-sm font-bold uppercase text-[#8f670c] sm:text-base" style="font-family: var(--font-open-sans), 'Open Sans', ui-sans-serif, system-ui, sans-serif">Raja Emas Indonesia</span></div>`;
  }
  function serviceIconPath(service) {
    const name = (service.name || "").toLowerCase();
    if (name.includes("beli")) return "M6.331 8h11.339a2 2 0 0 1 1.977 2.304l-1.255 8.152a3 3 0 0 1 -2.966 2.544h-6.852a3 3 0 0 1 -2.965 -2.544l-1.255 -8.152a2 2 0 0 1 1.977 -2.304z M9 11v-5a3 3 0 0 1 6 0v5";
    if (name.includes("jual") || name.includes("gadai") || name.includes("buyback")) return "M7 15h-3a1 1 0 0 1 -1 -1v-8a1 1 0 0 1 1 -1h12a1 1 0 0 1 1 1v3 M7 10a1 1 0 0 1 1 -1h12a1 1 0 0 1 1 1v8a1 1 0 0 1 -1 1h-12a1 1 0 0 1 -1 -1l0 -8 M12 14a2 2 0 1 0 4 0a2 2 0 0 0 -4 0";
    if (name.includes("cek") || name.includes("uji") || name.includes("taksir")) return "M3 10a7 7 0 1 0 14 0a7 7 0 1 0 -14 0 M21 21l-6 -6 M7 10l2 2l4 -4";
    return "M3 12a9 9 0 1 0 18 0a9 9 0 1 0 -18 0 M12 16v.01 M12 13a2 2 0 0 0 .914 -3.782a1.98 1.98 0 0 0 -2.414 .483";
  }
  function formatKioskServiceName(name) {
    const trimmed = String(name || "").trim();
    if (trimmed !== trimmed.toLocaleUpperCase("id-ID")) return trimmed;
    return trimmed.toLocaleLowerCase("id-ID").replace(/(^|\s)\S/g, (letter) => letter.toLocaleUpperCase("id-ID"));
  }
  function formatWaDisplay(phone) {
    const digits = String(phone || "").replace(/\D/g, "");
    if (digits.length >= 10) return digits.replace(/^(\d{4})(\d{4})(\d+)$/, "$1-$2-$3");
    return phone;
  }

  R.mountBranchDeviceGate({
    label: "Kiosk",
    onReady({ branchCode, app }) {
      const state = {
        branchCode, services: [], branchLabel: "", loadingServices: true, servicesError: null,
        ticketError: null, issuedTicket: null, issuedEstimateMinutes: null, issuing: false,
        selectedServiceId: null, customerName: "", customerPhone: "", touchedPhone: false, touchedName: false,
        lookupFound: false, online: navigator.onLine, printing: false, idempotencyKey: null,
      };
      app.innerHTML = `<div class="relative flex min-h-dvh flex-col overflow-x-hidden bg-[#f6f6ff] text-[#0f052c]" data-kiosk-root="">${kioskBackground()}<header class="print-hidden sticky top-0 z-20 h-16 shrink-0 border-b border-white/60 bg-white/30 backdrop-blur-xl sm:h-20"><div class="mx-auto flex h-full w-full max-w-[1280px] items-center justify-between gap-3 px-4 sm:px-8 lg:px-12">${displayBrand()}<div class="flex items-center gap-2.5" data-kiosk-online=""></div></div></header><div data-kiosk-main=""></div><div data-kiosk-print=""></div></div>`;
      const root = app.querySelector("[data-kiosk-root]");
      const onlineEl = app.querySelector("[data-kiosk-online]");
      const mainEl = app.querySelector("[data-kiosk-main]");
      const printEl = app.querySelector("[data-kiosk-print]");
      const $ = (sel) => app.querySelector(sel);
      let idleTimer = null, printResetTimer = null, afterPrintHandler = null, lookupTimer = null, lookupSeq = 0;

      function branchName() { return state.branchLabel ? R.formatBranchShortName(state.branchLabel) : branchCode; }
      function normalizePhoneDigits(raw) { const d = String(raw).replace(/\D/g, ""); return d.startsWith("0") ? `62${d.slice(1)}` : d; }
      function phoneInfo() {
        const raw = state.customerPhone;
        const hasInvalid = /[^\d\s+\-()]/.test(raw);
        const digits = normalizePhoneDigits(raw);
        return { valid: !hasInvalid && digits.startsWith("62") && digits.length >= 10 && digits.length <= 15, digits };
      }
      function phoneError() {
        if (!state.touchedPhone) return "";
        if (!state.customerPhone.trim()) return "Nomor HP wajib diisi";
        if (!phoneInfo().valid) return "Format nomor HP belum sesuai (10-15 digit nomor Indonesia)";
        return "";
      }
      function nameError() {
        if (!state.touchedName) return "";
        if (!state.customerName.trim()) return "Nama lengkap wajib diisi";
        return "";
      }
      function selectedService() { return state.services.find((s) => String(s.id) === state.selectedServiceId) || null; }
      function canSubmit() { return state.online && !state.issuing && phoneInfo().valid && state.customerName.trim().length > 0 && selectedService() !== null; }

      function renderOnline() {
        onlineEl.innerHTML = state.online
          ? `<span class="inline-flex h-8 items-center gap-1.5 rounded-full border border-[#bbf7d0] bg-[#f0fdf4] px-3 text-[13px] font-medium text-[#166534]"><span aria-hidden="true" class="h-2 w-2 rounded-full bg-[#16a34a]"></span>Online</span>`
          : `<span class="inline-flex h-8 items-center gap-1.5 rounded-full border border-[#fecaca] bg-[#fef2f2] px-3 text-[13px] font-medium text-[#b91c1c]"><span aria-hidden="true" class="h-2 w-2 rounded-full bg-[#dc2626]"></span>Offline</span>`;
      }

      function welcomeCard() {
        return `<section aria-labelledby="brand-title" class="${glass} relative flex flex-col gap-6 overflow-hidden p-6 sm:p-8"><div class="relative flex flex-col gap-2.5"><h2 id="brand-title" class="text-2xl font-bold leading-snug text-[#371f76] sm:text-[26px]">Selamat datang di Raja Emas Indonesia</h2><p class="flex items-start gap-2 text-base text-[#525252]"><svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="#966e0e" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" class="mt-0.5 shrink-0"><path d="M9 11a3 3 0 1 0 6 0a3 3 0 0 0 -6 0"></path><path d="M17.657 16.657l-4.243 4.243a2 2 0 0 1 -2.827 0l-4.244 -4.243a8 8 0 1 1 11.314 0"></path></svg><span>${esc(branchName())}</span></p></div><div class="relative flex items-center justify-center py-2"><div aria-hidden="true" class="absolute h-60 w-60 rounded-full" style="background: radial-gradient(circle, rgba(225,193,98,0.38) 0%, rgba(225,193,98,0.12) 45%, rgba(225,193,98,0) 70%)"></div><img src="/kiosk-emas.webp?v=8b00211f" alt="Emas Raja Emas Indonesia" class="relative h-52 w-auto rounded-2xl object-contain drop-shadow-[0_16px_32px_rgba(150,110,14,0.28)]"></div></section>`;
      }
      function offlineCard() {
        return `<section role="alert" aria-labelledby="off-title" class="${glass} flex min-h-[380px] flex-col items-center justify-center gap-5 p-8 text-center sm:p-12"><span aria-hidden="true" class="flex h-20 w-20 items-center justify-center rounded-full border border-[#ffe2e2] bg-[#fef2f2] text-[#dc2626]"><svg width="40" height="40" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><path d="M12 18l.01 0"></path><path d="M9.172 15.172a4 4 0 0 1 5.656 0"></path><path d="M6.343 12.343a7.963 7.963 0 0 1 3.864 -2.14m4.163 .155a7.965 7.965 0 0 1 3.287 2"></path><path d="M3.515 9.515a12 12 0 0 1 3.544 -2.455m3.101 -.92a12 12 0 0 1 10.325 3.374"></path><path d="M3 3l18 18"></path></svg></span><div class="flex max-w-md flex-col gap-2"><h1 id="off-title" class="text-2xl font-bold text-[#0f052c]">Koneksi terputus</h1><p class="text-base leading-relaxed text-[#525252]">Pengambilan nomor antrian sementara tidak tersedia. Silakan hubungi petugas di counter.</p></div><p class="inline-flex h-10 items-center gap-2.5 rounded-full border border-[#eceafe] bg-white/70 px-4 text-sm text-[#525252]"><svg class="animate-spin" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="#5436aa" stroke-width="2" stroke-linecap="round" aria-hidden="true"><path d="M12 3a9 9 0 1 0 9 9"></path></svg>Mencoba menghubungkan kembali…</p></section>`;
      }
      function errorSvg() { return `<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" class="shrink-0"><circle cx="12" cy="12" r="9"></circle><path d="M12 8v4"></path><path d="M12 16h.01"></path></svg>`; }
      const inputBase = "h-14 w-full rounded-xl border bg-white px-4 text-lg text-[#0f052c] placeholder:text-[#737373] focus:outline-none focus:ring-3 focus:ring-[#d7d4fc] [&:-webkit-autofill]:shadow-[inset_0_0_0_1000px_#ffffff] [&:-webkit-autofill]:[-webkit-text-fill-color:#0f052c]";

      function formCard() {
        return `<section aria-labelledby="form-title" class="${glass} flex flex-col gap-5 p-5 sm:p-7 lg:px-9 lg:py-6"><h1 id="form-title" class="text-xl font-bold text-[#0f052c]">Ambil nomor antrian</h1><hr class="m-0 border-0 border-t border-dashed border-[#d7d4fc]"><form data-kiosk-form="" class="flex flex-col gap-5" novalidate=""><div class="flex flex-col gap-3"><h2 class="flex items-center gap-2.5 text-base font-normal text-[#0f052c]"><span aria-hidden="true" class="inline-flex h-6 w-6 items-center justify-center rounded-full bg-[#eceafe] text-[13px] font-semibold text-[#371f76]">1</span>Data diri</h2><div class="grid gap-4 sm:grid-cols-2"><div class="flex flex-col gap-1.5"><label for="kiosk-phone" class="text-base font-medium text-[#525252]">Nomor HP</label><input id="kiosk-phone" data-kiosk-phone="" type="tel" inputmode="numeric" required="" placeholder="08xx-xxxx-xxxx" autocomplete="off" class="${inputBase} border-[#d4d4d4] focus:border-[#371f76]"><div data-kiosk-phone-error=""></div></div><div class="flex flex-col gap-1.5"><label for="kiosk-name" class="text-base font-medium text-[#525252]">Nama lengkap</label><input id="kiosk-name" data-kiosk-name="" type="text" required="" placeholder="Masukkan nama lengkap" autocomplete="off" class="${inputBase} border-[#d4d4d4] focus:border-[#371f76]"><div data-kiosk-name-error=""></div></div></div></div><hr class="m-0 border-0 border-t border-dashed border-[#d7d4fc]"><div class="flex flex-col gap-3"><h2 class="flex items-center gap-2.5 text-base font-normal text-[#0f052c]"><span aria-hidden="true" class="inline-flex h-6 w-6 items-center justify-center rounded-full bg-[#eceafe] text-[13px] font-semibold text-[#371f76]">2</span>Pilih layanan</h2><div data-kiosk-services=""></div></div><div data-kiosk-ticket-error=""></div><hr class="m-0 border-0 border-t border-dashed border-[#d7d4fc]"><button type="submit" data-kiosk-submit="" disabled="" class="inline-flex h-14 w-full items-center justify-center gap-2 rounded-full bg-[#371f76] px-7 text-lg font-semibold text-[#f6f6ff] transition hover:bg-[#5436aa] disabled:cursor-not-allowed disabled:bg-[#e5e5e5] disabled:text-[#525252]">Ambil nomor antrian</button></form></section>`;
      }
      function receiptMain() {
        const t = state.issuedTicket;
        return `<main class="print-hidden relative z-10 mx-auto flex w-full max-w-[1280px] flex-1 items-center justify-center px-4 py-8 sm:px-8 sm:pb-16"><section aria-live="polite" aria-labelledby="ok-title" class="${glass} flex w-full max-w-[640px] flex-col gap-6 p-6 sm:px-10 sm:py-9"><h1 id="ok-title" class="text-center text-2xl font-bold text-[#0f052c] sm:text-[26px]">Nomor antrian kamu</h1><div class="flex flex-col items-center gap-2 text-center"><p class="text-7xl font-semibold leading-none tracking-[-2px] text-[#371f76] tabular-nums sm:text-[112px]">${esc(t.ticket_code)}</p><p class="text-base text-[#525252]">${esc(t.service_name)}${state.issuedEstimateMinutes ? ` · Estimasi waktu tunggu ± ${esc(state.issuedEstimateMinutes)} menit` : ""}</p></div><div class="flex items-center gap-4 rounded-2xl border border-[#bbf7d0] bg-[#f0fdf4] px-5 py-4"><span aria-hidden="true" class="flex shrink-0 text-[#15803d]"><svg width="36" height="36" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><path d="M3 21l1.65 -3.8a9 9 0 1 1 3.4 2.9l-5.05 .9"></path><path d="M9 10a.5 .5 0 0 0 1 0v-1a.5 .5 0 0 0 -1 0v1a5 5 0 0 0 5 5h1a.5 .5 0 0 0 0 -1h-1a.5 .5 0 0 0 0 1"></path></svg></span><p class="text-base leading-relaxed text-[#14532d] sm:text-[17px]">Link untuk memantau antrian akan dikirim ke WhatsApp <span class="font-semibold tabular-nums whitespace-nowrap">${esc(t.phone ? formatWaDisplay(t.phone) : "-")}</span></p></div><div class="grid gap-3 sm:grid-cols-2"><button type="button" data-kiosk-print-btn="" class="inline-flex h-14 w-full items-center justify-center gap-2 rounded-full border border-[#371f76] bg-white/70 px-7 text-lg font-semibold text-[#371f76] transition hover:bg-[#f6f6ff] disabled:opacity-50"><svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M17 17h2a2 2 0 0 0 2 -2v-4a2 2 0 0 0 -2 -2h-14a2 2 0 0 0 -2 2v4a2 2 0 0 0 2 2h2"></path><path d="M17 9v-4a2 2 0 0 0 -2 -2h-6a2 2 0 0 0 -2 2v4"></path><path d="M7 15a2 2 0 0 1 2 -2h6a2 2 0 0 1 2 2v4a2 2 0 0 1 -2 2h-6a2 2 0 0 1 -2 -2l0 -4"></path></svg><span>Cetak tiket</span></button><button type="button" data-kiosk-done="" class="inline-flex h-14 w-full items-center justify-center rounded-full bg-[#371f76] px-7 text-lg font-semibold text-[#f6f6ff] transition hover:bg-[#5436aa]">Selesai</button></div></section></main>`;
      }
      function printMarkup() {
        const t = state.issuedTicket;
        if (!t) return "";
        return `<div class="print-ticket kiosk-print-ticket hidden bg-white p-1.5 text-center text-black"><p class="text-xs font-extrabold uppercase tracking-wider">Raja Emas Indonesia</p><p class="mt-0.5 text-xs font-semibold">${esc(t.branch_name)}</p>${t.customer_name ? `<p class="mt-0.5 text-xs font-bold text-black">${esc(t.customer_name)}</p>` : ""}${t.phone ? `<p class="mt-0.5 text-[11px] text-black">${esc(t.phone)}</p>` : ""}<div class="my-2 border-y border-dashed border-black py-2.5"><p class="text-xs font-bold uppercase tracking-wider">Nomor antrian</p><p class="mt-1 text-[52px] font-black leading-none tracking-tight">${esc(t.ticket_code)}</p></div><p class="text-base font-extrabold">${esc(t.service_name)}</p><p class="mt-1 text-xs font-medium">${esc(R.formatDateTime(t.queued_at))}</p><p class="mt-2 border-t border-dashed border-black pt-2 text-[11px] font-medium">Mohon menunggu nomor dipanggil di layar.</p></div>`;
      }

      function updateErrors() {
        const pe = phoneError(), ne = nameError();
        const phoneEl = $("[data-kiosk-phone]"), nameEl = $("[data-kiosk-name]");
        const setField = (el, err, box) => {
          if (!el || !box) return;
          el.className = `${inputBase} ${err ? "border-[#dc2626] focus:border-[#dc2626]" : "border-[#d4d4d4] focus:border-[#371f76]"}`;
          box.innerHTML = err ? `<p class="flex items-center gap-1.5 text-xs font-medium text-[#dc2626]">${errorSvg()}<span>${esc(err)}</span></p>` : "";
        };
        setField(phoneEl, pe, $("[data-kiosk-phone-error]"));
        setField(nameEl, ne, $("[data-kiosk-name-error]"));
      }
      function updateServices() {
        const box = $("[data-kiosk-services]");
        if (!box) return;
        if (state.loadingServices) { box.innerHTML = R.loadingStateHtml("Memuat layanan..."); return; }
        if (state.servicesError) { box.innerHTML = R.errorStateHtml(state.servicesError, 'data-kiosk-retry=""'); R.hydrateIcons(box); return; }
        if (!state.services.length) {
          box.innerHTML = `<div class="py-6 text-center"><span data-icon="store" data-icon-class="text-2xl text-slate-400"></span><p class="mt-2 font-bold text-[#0f052c]">Belum ada layanan aktif</p><p class="mt-1 text-xs text-[#525252]">Hubungi petugas untuk mengaktifkan layanan.</p></div>`;
          R.hydrateIcons(box); return;
        }
        box.innerHTML = `<div role="group" aria-label="Pilih layanan" class="grid gap-3 sm:grid-cols-2">${state.services.map((service) => {
          const selected = String(service.id) === state.selectedServiceId;
          return `<button type="button" data-kiosk-service="${esc(service.id)}" aria-pressed="${selected}" class="flex h-[72px] w-full items-center gap-3.5 rounded-2xl px-4 text-left transition focus-visible:outline-none focus-visible:ring-3 focus-visible:ring-[#371f76] ${selected ? "border-[1.5px] border-[#5436aa] bg-[#eceafe]/85" : "border border-[#eceafe] bg-white/70 hover:border-[#b3abf2]"}"><span aria-hidden="true" class="flex w-7 shrink-0 items-center justify-center ${selected ? "text-[#371f76]" : "text-[#724f10]"}"><svg width="26" height="26" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><path d="${serviceIconPath(service)}"></path></svg></span><span class="flex min-w-0 flex-1 flex-col"><span class="truncate text-[17px] font-medium leading-tight text-[#0f052c]">${esc(formatKioskServiceName(service.name))}</span><span class="text-sm text-[#525252]">Estimasi waktu ± ${esc(service.avg_duration_minutes)} menit</span></span>${selected ? `<span class="flex shrink-0 text-[#371f76]"><svg width="22" height="22" viewBox="0 0 24 24" fill="currentColor" aria-label="Dipilih"><path d="M12 2c5.523 0 10 4.477 10 10s-4.477 10 -10 10s-10 -4.477 -10 -10s4.477 -10 10 -10zm3.293 7.293a1 1 0 0 0 -1.414 0l-3.293 3.293l-1.293 -1.293a1 1 0 1 0 -1.414 1.414l2 2a1 1 0 0 0 1.414 0l4 -4a1 1 0 0 0 0 -1.414z"></path></svg></span>` : `<span aria-hidden="true" class="m-[1px] h-5 w-5 shrink-0 rounded-full border-[1.5px] border-[#737373]"></span>`}</button>`;
        }).join("")}</div>`;
      }
      function updateTicketError() {
        const box = $("[data-kiosk-ticket-error]");
        if (box) box.innerHTML = state.ticketError ? R.alertHtml("danger", null, esc(state.ticketError)) : "";
        if (box) R.hydrateIcons(box);
      }
      function updateSubmit() {
        const btn = $("[data-kiosk-submit]");
        if (!btn) return;
        btn.disabled = !canSubmit();
        btn.innerHTML = state.issuing ? `${R.icon("spinner", "", "sm", true)}<span>Membuat nomor antrian...</span>` : "Ambil nomor antrian";
      }

      function renderMain() {
        clearIdle();
        if (state.issuedTicket) {
          mainEl.innerHTML = receiptMain();
          printEl.innerHTML = printMarkup();
          scheduleIdleReset();
          return;
        }
        printEl.innerHTML = "";
        mainEl.innerHTML = `<main class="print-hidden relative z-10 mx-auto grid w-full max-w-[1280px] flex-1 content-start items-start gap-6 px-4 py-6 sm:px-8 sm:py-8 lg:grid-cols-[340px_minmax(0,1fr)] lg:gap-8 lg:px-12 lg:py-10">${welcomeCard()}${state.online ? formCard() : offlineCard()}</main>`;
        R.hydrateIcons(mainEl);
        if (state.online) {
          const phoneEl = $("[data-kiosk-phone]"), nameEl = $("[data-kiosk-name]"), form = $("[data-kiosk-form]");
          if (phoneEl) {
            phoneEl.value = state.customerPhone;
            phoneEl.addEventListener("input", (e) => { state.customerPhone = e.target.value; updateErrors(); updateSubmit(); scheduleLookup(); });
            phoneEl.addEventListener("blur", () => { state.touchedPhone = true; updateErrors(); });
          }
          if (nameEl) {
            nameEl.value = state.customerName;
            nameEl.addEventListener("input", (e) => { state.customerName = e.target.value; updateErrors(); updateSubmit(); });
            nameEl.addEventListener("blur", () => { state.touchedName = true; updateErrors(); });
          }
          if (form) form.addEventListener("submit", submitTicket);
          updateErrors(); updateServices(); updateTicketError(); updateSubmit();
        }
      }

      function scheduleLookup() {
        if (lookupTimer) clearTimeout(lookupTimer);
        const digits = state.customerPhone.replace(/\D/g, "");
        if (digits.length < 8) { state.lookupFound = false; return; }
        const seq = ++lookupSeq;
        lookupTimer = setTimeout(async () => {
          try {
            const res = await R.api.kioskCustomerLookup(digits, branchCode);
            if (seq !== lookupSeq) return;
            if (res.found && res.customer_name) {
              state.customerName = res.customer_name; state.lookupFound = true;
              const nameEl = $("[data-kiosk-name]");
              if (nameEl) nameEl.value = res.customer_name;
              updateSubmit();
            } else state.lookupFound = false;
          } catch { if (seq === lookupSeq) state.lookupFound = false; }
        }, 350);
      }

      async function loadServices() {
        state.loadingServices = true; state.servicesError = null; updateServices();
        try {
          const display = await R.api.display(branchCode);
          state.branchLabel = display.branch.name;
          state.services = (display.services || []).filter((service) => service.active);
          const span = mainEl.querySelector("#brand-title");
          const loc = mainEl.querySelector("#brand-title + p span");
          if (loc) loc.textContent = branchName();
        } catch (err) { state.servicesError = err; }
        finally { state.loadingServices = false; updateServices(); }
      }

      async function submitTicket(event) {
        event.preventDefault();
        state.touchedPhone = true; state.touchedName = true; updateErrors();
        if (!state.online || !selectedService() || state.issuing) return;
        const trimmedName = state.customerName.trim(), trimmedPhone = state.customerPhone.trim();
        if (!trimmedName || !phoneInfo().valid) return;
        state.issuing = true; state.ticketError = null; updateTicketError(); updateSubmit();
        if (!state.idempotencyKey) state.idempotencyKey = (window.crypto && crypto.randomUUID) ? crypto.randomUUID() : `${Date.now()}-${Math.random().toString(36).slice(2)}`;
        try {
          const service = selectedService();
          const receipt = await R.api.createKioskTicket(service.id, branchCode, trimmedName, trimmedPhone, state.idempotencyKey);
          state.idempotencyKey = null;
          state.issuedEstimateMinutes = service.avg_duration_minutes;
          state.issuedTicket = receipt;
          state.issuing = false;
          renderMain();
        } catch (err) {
          state.ticketError = R.errorMessage(err);
          state.issuing = false; updateTicketError(); updateSubmit();
        }
      }

      function clearPrintListeners() {
        if (printResetTimer) { clearTimeout(printResetTimer); printResetTimer = null; }
        if (afterPrintHandler) { window.removeEventListener("afterprint", afterPrintHandler); afterPrintHandler = null; }
      }
      function resetKiosk() {
        clearPrintListeners(); clearIdle();
        state.idempotencyKey = null; state.issuedTicket = null; state.issuedEstimateMinutes = null;
        state.selectedServiceId = null; state.customerName = ""; state.customerPhone = "";
        state.touchedName = false; state.touchedPhone = false; state.lookupFound = false; state.ticketError = null; state.printing = false;
        renderMain();
      }
      function clearIdle() {
        if (idleTimer) { clearTimeout(idleTimer); idleTimer = null; }
        window.removeEventListener("pointerdown", bumpIdle);
        window.removeEventListener("keydown", bumpIdle);
      }
      let idleBound = false;
      function bumpIdle() { if (!state.issuedTicket) return; if (idleTimer) clearTimeout(idleTimer); idleTimer = setTimeout(resetKiosk, 45000); }
      function scheduleIdleReset() {
        if (!idleBound) { window.addEventListener("pointerdown", bumpIdle, { passive: true }); window.addEventListener("keydown", bumpIdle, { passive: true }); idleBound = true; }
        bumpIdle();
      }
      function handlePrintTicket() {
        if (state.printing) return;
        state.printing = true;
        const btn = $("[data-kiosk-print-btn]"); if (btn) btn.disabled = true;
        clearPrintListeners();
        let completed = false;
        const finishPrint = () => {
          if (completed) return; completed = true; clearPrintListeners();
          printResetTimer = setTimeout(() => resetKiosk(), 150);
        };
        afterPrintHandler = finishPrint;
        window.addEventListener("afterprint", finishPrint, { once: true });
        printResetTimer = setTimeout(finishPrint, 10000);
        try { window.print(); } catch { finishPrint(); }
      }

      root.addEventListener("click", (event) => {
        const svc = event.target.closest("[data-kiosk-service]");
        if (svc) { state.selectedServiceId = svc.getAttribute("data-kiosk-service"); updateServices(); updateSubmit(); return; }
        if (event.target.closest("[data-kiosk-retry]")) { void loadServices(); return; }
        if (event.target.closest("[data-kiosk-print-btn]")) { handlePrintTicket(); return; }
        if (event.target.closest("[data-kiosk-done]")) { resetKiosk(); }
      });
      window.addEventListener("online", () => { state.online = true; renderOnline(); if (!state.issuedTicket) { state.issuing = false; renderMain(); } });
      window.addEventListener("offline", () => { state.online = false; renderOnline(); if (!state.issuedTicket) { state.issuing = false; renderMain(); } });

      renderOnline();
      renderMain();
      void loadServices();
      R.useQueueSocket(`display.${branchCode}`, () => {}, { pollInterval: 30000, fallback: async () => undefined });
    },
  });
})();
