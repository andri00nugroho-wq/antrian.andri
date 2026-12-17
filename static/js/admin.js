(function () {
  "use strict";
  const R = window.REI;
  const C = window.REICommon;
  const esc = R.escapeHtml;

  function paint(el, html) {
    const active = document.activeElement;
    const id = active && active.id ? active.id : "";
    const keep = active && active.getAttribute ? active.getAttribute("data-paint-focus") : "";
    const start = active && typeof active.selectionStart === "number" ? active.selectionStart : null;
    const end = active && typeof active.selectionEnd === "number" ? active.selectionEnd : null;
    el.innerHTML = html;
    R.hydrateIcons(el);
    if (id || keep) {
      const next = keep ? el.querySelector(`[data-paint-focus="${CSS.escape(keep)}"]`) : el.querySelector("#" + CSS.escape(id));
      if (next) {
        next.focus();
        if (start !== null && typeof next.setSelectionRange === "function") {
          try { next.setSelectionRange(start, end === null ? start : end); } catch {}
        }
      }
    }
  }

  function transactionBadge(status, outcome) {
    if (status === "completed") {
      if (outcome === "no_transaction") return R.badgeHtml("danger", "Tidak transaksi");
      return R.badgeHtml("success", "Jadi transaksi");
    }
    if (status === "skipped" || status === "cancelled") return R.badgeHtml("danger", "Tidak transaksi");
    return R.badgeHtml("gold", "Dalam proses");
  }

  function formatServiceDuration(ticket) {
    if (ticket.started_at && ticket.completed_at) {
      const startMs = new Date(ticket.started_at).getTime();
      const endMs = new Date(ticket.completed_at).getTime();
      if (Number.isFinite(startMs) && Number.isFinite(endMs) && endMs >= startMs) {
        const totalSeconds = Math.round((endMs - startMs) / 1000);
        const mins = Math.floor(totalSeconds / 60);
        const secs = totalSeconds % 60;
        if (mins === 0) return `${secs} detik`;
        return secs > 0 ? `${mins} menit ${secs} detik` : `${mins} menit`;
      }
    }
    if (ticket.started_at && ticket.status === "serving") {
      return `Sedang dilayani (mulai ${R.formatTime(ticket.started_at)})`;
    }
    return `± ${ticket.service.avg_duration_minutes} menit (estimasi)`;
  }

  function ticketDetailSpec(ticket) {
    const details = [
      { label: "Nama customer", value: esc(ticket.customer_name || "Pelanggan umum") },
      { label: "Jenis layanan", value: esc(`${ticket.service.code} · ${ticket.service.name}`) },
      { label: "No tiket", value: `<span class="font-black text-navy">${esc(ticket.ticket_code)}</span>` },
      { label: "No HP", value: `<span class="font-mono">${esc(ticket.phone || "-")}</span>` },
      { label: "Waktu ambil tiket", value: esc(R.formatDateTime(ticket.queued_at)) },
      { label: "Durasi pelayanan", value: esc(formatServiceDuration(ticket)) },
      { label: "Status", value: R.ticketBadgeHtml(ticket.status) },
    ];
    if (ticket.xrf_result) details.push({ label: "Keterangan / Hasil XRF", value: esc(ticket.xrf_result) });
    return {
      title: `Detail Tiket · ${ticket.ticket_code}`,
      description: ticket.counter && ticket.counter.name ? `Dilayani di ${ticket.counter.name}` : "Informasi lengkap tiket antrian",
      body: `<dl class="divide-y divide-line text-sm">${details.map((item) => `<div class="flex items-center justify-between gap-4 py-3 first:pt-0 last:pb-0"><dt class="shrink-0 text-muted">${item.label}</dt><dd class="text-right font-bold text-ink">${item.value}</dd></div>`).join("")}</dl>`,
      footer: C.button({ variant: "primary", size: "md", label: "Tutup", attrs: "data-modal-close" }),
    };
  }

  function mountDashboard(container, ctx) {
    let date = C.businessDateInputValue();
    let data = null;
    let loading = true;
    let refreshing = false;
    let error = null;
    let reqId = 0;
    let destroyed = false;

    async function load(background) {
      const id = ++reqId;
      error = null;
      if (background && data !== null) refreshing = true; else loading = true;
      render();
      try {
        const result = await R.api.adminDashboard(date);
        if (id !== reqId || destroyed) return;
        data = result;
      } catch (failure) {
        if (id === reqId && !destroyed) error = failure;
      } finally {
        if (id === reqId && !destroyed) { loading = false; refreshing = false; render(); }
      }
    }

    function render() {
      if (destroyed) return;
      const branch = ctx.session.branch;
      const dashboard = data;
      const branchCode = branch && branch.code ? branch.code : dashboard && dashboard.branch ? dashboard.branch.code : null;
      const maxBusy = Math.max(1, ...(dashboard && dashboard.busy_hours ? dashboard.busy_hours.items.map((item) => item.count) : []));
      let html = `<div><section class="relative mb-5 overflow-hidden rounded-3xl border border-white/80 bg-white/80 p-6 text-[#0f052c] shadow-[0_18px_42px_-24px_rgba(55,31,118,0.28)] backdrop-blur-xl sm:p-8"><div class="absolute -right-20 -top-24 h-72 w-72 rounded-full bg-[#e1c162]/20 blur-3xl"></div><div class="absolute bottom-0 right-1/4 h-32 w-32 rounded-full bg-[#371f76]/10 blur-2xl"></div><div class="relative flex flex-col justify-between gap-6 lg:flex-row lg:items-end"><div><p class="text-[10px] font-extrabold uppercase tracking-[0.2em] text-[#966e0e]">Operasional cabang</p><h1 class="mt-2 text-2xl font-black tracking-tight text-[#371f76] sm:text-3xl">${esc((branch && branch.name) || (dashboard && dashboard.branch && dashboard.branch.name) || "Ringkasan antrian")}</h1><p class="mt-2 max-w-xl text-sm leading-relaxed text-[#525252]">Pantau antrean, layanan, booking, dan status WhatsApp cabang Anda.</p><div class="mt-4 flex flex-wrap gap-2">${R.badgeHtml("gold", esc(branchCode || "PUSAT"))}${R.badgeHtml("success", `${R.icon("shield")}Khusus cabang ini`)}</div></div><div class="flex flex-wrap gap-2">${C.buttonLink({ href: "/loket", target: "_blank", variant: "outline", icon: "desktop", className: "border-[#d9d6e4] bg-white/90 text-[#371f76] hover:bg-[#f6f6ff]", label: "Buka loket" })}${C.buttonLink({ href: branchCode ? `/tv?branch=${encodeURIComponent(branchCode)}` : "/tv", target: "_blank", variant: "gold", icon: "desktop", label: "Buka TV cabang" })}${C.buttonLink({ href: branchCode ? `/kiosk?branch=${encodeURIComponent(branchCode)}` : "/kiosk", target: "_blank", variant: "outline", icon: "qrcode", className: "border-[#d9d6e4] bg-white/90 text-[#371f76] hover:bg-[#f6f6ff]", label: "Buka kiosk" })}${C.button({ variant: "ghost", size: "icon", icon: "refresh", loading: refreshing, className: "text-[#371f76] hover:bg-[#f6f6ff]", attrs: 'data-dash-refresh aria-label="Segarkan ringkasan"' })}</div></div></section><section class="${C.CARD_BASE} mb-5 p-4 sm:p-5"><div class="flex flex-col gap-3 sm:flex-row sm:items-end sm:justify-between">${C.field({ label: "Tanggal laporan", htmlFor: "dashboard-date", className: "sm:max-w-56", children: C.input({ id: "dashboard-date", type: "date", value: date, required: true }) })}<p class="text-xs font-semibold text-muted">Menampilkan rekap antrean sesuai tanggal yang dipilih.</p></div></section>`;
      if (error && !dashboard) {
        html += C.card(`<div class="p-6">${C.errorState(error, "data-dash-retry")}</div>`);
      } else if (loading) {
        html += C.card(C.loading("Memuat ringkasan..."));
      } else if (dashboard) {
        if (error) html += C.alert("danger", `Data terakhir masih ditampilkan. ${esc(R.errorMessage(error))}`, null, "mb-4");
        const totals = dashboard.daily.totals;
        html += `<div class="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">${C.statCard({ icon: "ticket", label: "Total tiket", value: totals.total, detail: R.formatDate(dashboard.daily.date) })}${C.statCard({ icon: "circleCheck", label: "Selesai", value: totals.completed, detail: `${totals.cancelled} dibatalkan`, tone: "blue" })}${C.statCard({ icon: "users", label: "Menunggu", value: dashboard.active_waiting, detail: "Antrian aktif", tone: "gold" })}${C.statCard({ icon: "headset", label: "Dilayani", value: dashboard.active_serving, detail: "Sedang berlangsung", tone: "navy" })}</div><div class="mt-5 grid items-start gap-5 2xl:grid-cols-[minmax(0,1.65fr)_minmax(320px,0.75fr)]">`;
        const heads = ["Layanan", "Total", "Menunggu", "Dipanggil", "Dilayani", "Selesai", "Dilewati", "Batal", "Rata-rata"];
        let tableInner;
        if (dashboard.daily.items.length) {
          tableInner = `<div class="overflow-x-auto"><table class="w-full min-w-[680px] border-collapse"><caption class="sr-only">Laporan tiket harian per layanan</caption><thead class="bg-slate-50"><tr>${heads.map((label) => `<th scope="col" class="${C.TABLE_HEAD}">${esc(label)}</th>`).join("")}</tr></thead><tbody class="divide-y divide-line">${dashboard.daily.items.map((item) => `<tr class="hover:bg-slate-50/70"><td class="${C.TABLE_CELL}"><p class="font-extrabold">${esc(item.service_name)}</p><p class="text-xs font-bold text-muted">${esc(item.service_code)}</p></td><td class="${C.TABLE_CELL} font-black">${esc(item.total)}</td><td class="${C.TABLE_CELL}">${esc(item.waiting)}</td><td class="${C.TABLE_CELL}">${esc(item.called)}</td><td class="${C.TABLE_CELL}">${esc(item.serving)}</td><td class="${C.TABLE_CELL} font-bold text-emerald-700">${esc(item.completed)}</td><td class="${C.TABLE_CELL}">${esc(item.skipped)}</td><td class="${C.TABLE_CELL}">${esc(item.cancelled)}</td><td class="${C.TABLE_CELL}">${Math.round(item.average_duration_minutes)} mnt</td></tr>`).join("")}</tbody><tfoot class="bg-slate-50"><tr><th scope="row" class="${C.TABLE_CELL} font-black">Total</th><td class="${C.TABLE_CELL} font-black">${esc(totals.total)}</td><td class="${C.TABLE_CELL}">-</td><td class="${C.TABLE_CELL}">-</td><td class="${C.TABLE_CELL}">-</td><td class="${C.TABLE_CELL} font-black text-emerald-700">${esc(totals.completed)}</td><td class="${C.TABLE_CELL}">-</td><td class="${C.TABLE_CELL}">${esc(totals.cancelled)}</td><td class="${C.TABLE_CELL}">${Math.round(totals.average_duration_minutes)} mnt</td></tr></tfoot></table></div>`;
        } else {
          tableInner = C.empty("chart", "Belum ada laporan", "Tidak ada tiket yang tercatat pada tanggal ini.");
        }
        html += C.card(`<div class="border-b border-line px-5 py-4 sm:px-6"><h2 class="font-black text-ink">Laporan harian per layanan</h2><p class="mt-1 text-xs text-muted">Rata-rata durasi hanya menghitung tiket yang telah selesai.</p></div>${tableInner}`, "overflow-hidden");
        let busyInner;
        if (dashboard.busy_hours.items.length) {
          busyInner = `<div class="mt-6 space-y-4">${dashboard.busy_hours.items.map((item) => `<div class="grid grid-cols-[54px_minmax(0,1fr)_28px] items-center gap-3"><span class="text-xs font-extrabold text-muted">${String(item.hour).padStart(2, "0")}:00</span><div class="h-3 overflow-hidden rounded-full bg-slate-100" role="img" aria-label="Pukul ${esc(item.hour)}: ${esc(item.count)} tiket"><div class="h-full rounded-full bg-gradient-to-r from-brand to-blue transition-[width]" style="width: ${item.count ? Math.max(4, (item.count / maxBusy) * 100) : 0}%"></div></div><span class="text-right text-xs font-black text-ink">${esc(item.count)}</span></div>`).join("")}</div>`;
        } else {
          busyInner = C.empty("clock", "Belum ada data jam", "Grafik akan muncul setelah ada tiket pada tanggal ini.");
        }
        html += C.card(`<div class="flex items-start justify-between gap-3"><div><h2 class="font-black text-ink">Jam tersibuk</h2><p class="mt-1 text-xs text-muted">Jumlah tiket berdasarkan waktu ambil.</p></div><span class="flex h-10 w-10 items-center justify-center rounded-xl bg-blue-50 text-blue-600">${R.icon("clock", "", "lg")}</span></div>${busyInner}`, "p-5 sm:p-6");
        html += `</div>`;
      } else {
        html += C.card(C.empty("chart", "Ringkasan belum tersedia", "Belum ada data yang dapat ditampilkan."));
      }
      html += `</div>`;
      paint(container, html);
    }

    container.addEventListener("click", (event) => {
      if (event.target.closest("[data-dash-refresh]")) void load(true);
      else if (event.target.closest("[data-dash-retry]")) void load(false);
    });
    container.addEventListener("change", (event) => {
      if (event.target.id === "dashboard-date") {
        date = event.target.value;
        if (date) void load(false);
      }
    });

    void load(false);
    return { destroy() { destroyed = true; reqId++; } };
  }

  function mountTickets(container, ctx) {
    let date = C.businessDateInputValue();
    let status = "";
    let serviceId = "";
    let data = null;
    let loading = true;
    let refreshing = false;
    let error = null;
    let services = null;
    let servicesLoading = true;
    let servicesError = null;
    let reqId = 0;
    let destroyed = false;
    let detailTicket = null;

    async function load(background) {
      const id = ++reqId;
      error = null;
      if (background && data !== null) refreshing = true; else loading = true;
      render();
      try {
        const result = await R.api.adminTickets({ date: date || undefined, status: status || undefined, service_id: serviceId || undefined, limit: 200 });
        if (id !== reqId || destroyed) return;
        data = result;
      } catch (failure) {
        if (id === reqId && !destroyed) error = failure;
      } finally {
        if (id === reqId && !destroyed) { loading = false; refreshing = false; render(); }
      }
    }

    async function loadServices() {
      servicesLoading = true;
      servicesError = null;
      render();
      try {
        services = await R.api.adminServices();
      } catch (failure) {
        servicesError = failure;
      } finally {
        servicesLoading = false;
        if (!destroyed) render();
      }
    }

    function renderModal() {
      if (destroyed) return;
      if (!detailTicket) { ctx.modal.close(); return; }
      const ticket = detailTicket;
      ctx.modal.render({
        ...ticketDetailSpec(ticket),
        size: "md",
        onClose: () => { detailTicket = null; renderModal(); },
        onEscape: () => { detailTicket = null; renderModal(); },
      }, `detail-${ticket.id}`);
    }

    function render() {
      if (destroyed) return;
      const tickets = data;
      let html = `<div>${C.pageHeader({ eyebrow: "Riwayat layanan", title: "Tiket", description: "Telusuri tiket berdasarkan tanggal, status, dan layanan.", actions: C.refreshButton(refreshing, "data-tickets-refresh") })}<section class="${C.CARD_BASE} mb-5 p-4 sm:p-5"><div class="grid gap-4 md:grid-cols-3">${C.field({ label: "Tanggal", htmlFor: "ticket-date", children: C.input({ id: "ticket-date", type: "date", value: date }) })}${C.field({ label: "Status", htmlFor: "ticket-status", children: C.select({ id: "ticket-status", value: status, options: [{ value: "", label: "Semua status" }, ...C.TICKET_STATUS_OPTIONS] }) })}${C.field({ label: "Layanan", htmlFor: "ticket-service", children: C.select({ id: "ticket-service", value: serviceId, disabled: servicesLoading, options: [{ value: "", label: "Semua layanan" }, ...(services || []).map((service) => ({ value: service.id, label: `${service.code} · ${service.name}${service.active ? "" : " (nonaktif)"}` }))] }) })}</div>${servicesError ? C.alert("danger", "Daftar layanan belum dapat dimuat. Filter layanan mungkin tidak tersedia.", null, "mt-4") : ""}</section><section class="${C.CARD_BASE} overflow-hidden">`;
      if (loading) {
        html += C.loading("Memuat tiket...");
      } else if (error && !tickets) {
        html += `<div class="p-6">${C.errorState(error, "data-tickets-retry")}</div>`;
      } else if (tickets) {
        if (error) html += C.alert("danger", `Data terakhir masih ditampilkan. ${esc(R.errorMessage(error))}`, null, "m-5");
        html += `<div class="flex items-center justify-between gap-3 border-b border-line px-5 py-4"><div><h2 class="font-black">Daftar tiket</h2><p class="mt-0.5 text-xs text-muted">Menampilkan ${tickets.items.length} dari ${tickets.total} tiket</p></div>${R.badgeHtml("info", `${esc(tickets.total)} total`)}</div>`;
        if (tickets.items.length) {
          html += `<div class="hidden overflow-x-auto md:block"><table class="w-full min-w-[920px] border-collapse"><caption class="sr-only">Daftar tiket administrasi</caption><thead class="bg-slate-50"><tr>${["Tiket", "Pelanggan", "Layanan", "Waktu ambil", "Counter", "Status", "Aksi"].map((label) => `<th scope="col" class="${C.TABLE_HEAD}">${esc(label)}</th>`).join("")}</tr></thead><tbody class="divide-y divide-line">${tickets.items.map((ticket) => `<tr class="hover:bg-slate-50/70"><td class="${C.TABLE_CELL}"><p class="font-black text-navy">${esc(ticket.ticket_code)}</p><p class="text-xs text-muted">${esc(ticket.service.code)}</p></td><td class="${C.TABLE_CELL}"><p class="font-bold">${esc(ticket.customer_name || "Pelanggan umum")}</p><p class="text-xs text-muted">${esc(ticket.phone || "-")}</p></td><td class="${C.TABLE_CELL}">${esc(ticket.service.name)}</td><td class="${C.TABLE_CELL}"><p class="font-bold">${esc(R.formatTime(ticket.queued_at))}</p><p class="text-xs text-muted">${esc(R.formatDate(ticket.ticket_date))}</p></td><td class="${C.TABLE_CELL}">${esc(ticket.counter && ticket.counter.name ? ticket.counter.name : "-")}</td><td class="${C.TABLE_CELL}">${R.ticketBadgeHtml(ticket.status)}</td><td class="${C.TABLE_CELL}">${C.button({ variant: "outline", size: "sm", icon: "circleInfo", label: "Lihat detail", attrs: `data-ticket-detail="${esc(ticket.id)}"` })}</td></tr>`).join("")}</tbody></table></div><div class="divide-y divide-line md:hidden">${tickets.items.map((ticket) => `<article class="space-y-4 p-5"><div class="flex items-start justify-between gap-3"><div><p class="text-xl font-black text-navy">${esc(ticket.ticket_code)}</p><p class="text-xs font-bold text-muted">${esc(ticket.service.code)} · ${esc(ticket.service.name)}</p></div>${R.ticketBadgeHtml(ticket.status)}</div><dl class="grid grid-cols-2 gap-3 text-sm"><div><dt class="text-xs text-muted">Pelanggan</dt><dd class="font-bold">${esc(ticket.customer_name || "Pelanggan umum")}</dd><dd class="text-xs text-muted">${esc(ticket.phone || "-")}</dd></div><div><dt class="text-xs text-muted">Waktu</dt><dd class="font-bold">${esc(R.formatTime(ticket.queued_at))}</dd></div><div><dt class="text-xs text-muted">Counter</dt><dd class="font-bold">${esc(ticket.counter && ticket.counter.name ? ticket.counter.name : "-")}</dd></div></dl>${C.button({ variant: "outline", size: "sm", icon: "circleInfo", label: "Lihat detail", className: "w-full", attrs: `data-ticket-detail="${esc(ticket.id)}"` })}</article>`).join("")}</div>`;
        } else {
          html += C.empty("ticket", "Tiket tidak ditemukan", "Ubah filter atau tanggal untuk melihat tiket lainnya.", C.button({ variant: "outline", size: "sm", icon: "refresh", label: "Muat ulang", attrs: "data-tickets-reload" }));
        }
      } else {
        html += C.empty("ticket", "Belum ada data tiket", "Tiket akan tampil di sini setelah tersedia.");
      }
      html += `</section></div>`;
      paint(container, html);
      renderModal();
    }

    container.addEventListener("click", (event) => {
      if (event.target.closest("[data-tickets-refresh]")) void load(true);
      else if (event.target.closest("[data-tickets-retry]") || event.target.closest("[data-tickets-reload]")) void load(false);
      else {
        const detail = event.target.closest("[data-ticket-detail]");
        if (detail && data) {
          detailTicket = data.items.find((t) => String(t.id) === detail.getAttribute("data-ticket-detail")) || null;
          renderModal();
        }
      }
    });
    container.addEventListener("change", (event) => {
      if (event.target.id === "ticket-date") { date = event.target.value; void load(false); }
      else if (event.target.id === "ticket-status") { status = event.target.value; void load(false); }
      else if (event.target.id === "ticket-service") { serviceId = event.target.value; void load(false); }
    });

    void loadServices();
    void load(false);
    return { destroy() { destroyed = true; reqId++; ctx.modal.close(); } };
  }

  function mountCustomers(container, ctx) {
    const branch = ctx.session.branch;
    let search = "";
    let txFilter = "";
    let data = null;
    let loading = true;
    let refreshing = false;
    let error = null;
    let reqId = 0;
    let destroyed = false;
    let socket = null;
    let searchTimer = null;

    async function load(background) {
      const id = ++reqId;
      error = null;
      if (background && data !== null) refreshing = true; else loading = true;
      render();
      try {
        const result = await R.api.adminTickets({ search: search.trim() || undefined, limit: 500 });
        if (id !== reqId || destroyed) return;
        data = result;
      } catch (failure) {
        if (id === reqId && !destroyed) error = failure;
      } finally {
        if (id === reqId && !destroyed) { loading = false; refreshing = false; render(); }
      }
    }

    function filterTickets() {
      const items = data && data.items ? data.items : [];
      return items.filter((ticket) => {
        const isTransacted = ticket.status === "completed" && ticket.transaction_outcome !== "no_transaction";
        const isNotTransacted = ticket.status === "skipped" || ticket.status === "cancelled" || (ticket.status === "completed" && ticket.transaction_outcome === "no_transaction");
        if (txFilter === "completed") return isTransacted;
        if (txFilter === "not_transacted") return isNotTransacted;
        if (txFilter === "in_progress") return ticket.status === "waiting" || ticket.status === "called" || ticket.status === "serving";
        return true;
      });
    }

    function render() {
      if (destroyed) return;
      const items = filterTickets();
      let html = `<div>${C.pageHeader({ eyebrow: branch ? `Cabang ${branch.name}` : "Pelanggan cabang", title: "Pelanggan", description: "Detail nama, no. HP, nomor tiket, layanan (jual/beli), dan status transaksi pelanggan pada cabang ini.", actions: C.refreshButton(refreshing, "data-cust-refresh") })}<section class="${C.CARD_BASE} mb-5 p-4 sm:p-5"><div class="flex flex-col gap-3 sm:flex-row sm:items-end sm:justify-between"><div class="grid flex-1 gap-3 sm:grid-cols-2 sm:max-w-xl">${C.field({ label: "Cari pelanggan", htmlFor: "customer-search", children: C.input({ id: "customer-search", type: "search", value: search, placeholder: "Cari nama, no. HP, atau no. tiket..." }) })}${C.field({ label: "Status transaksi", htmlFor: "customer-tx-filter", children: C.select({ id: "customer-tx-filter", value: txFilter, options: [{ value: "", label: "Semua status" }, { value: "completed", label: "Jadi transaksi" }, { value: "not_transacted", label: "Tidak transaksi" }, { value: "in_progress", label: "Dalam proses" }] }) })}</div>${branch ? R.badgeHtml("info", `Cabang: ${esc(branch.name)} (${esc(branch.code)})`) : ""}</div></section><section class="${C.CARD_BASE} overflow-hidden">`;
      if (loading) {
        html += C.loading("Memuat data pelanggan...");
      } else if (error && !data) {
        html += `<div class="p-6">${C.errorState(error, "data-cust-retry")}</div>`;
      } else {
        if (error) html += C.alert("danger", `Data terakhir masih ditampilkan. ${esc(R.errorMessage(error))}`, null, "m-5");
        html += `<div class="flex items-center justify-between gap-3 border-b border-line px-5 py-4"><div><h2 class="font-black">Detail pelanggan cabang</h2><p class="mt-0.5 text-xs text-muted">Menampilkan ${items.length} data kunjungan pelanggan pada cabang ini</p></div>${R.badgeHtml("info", `${items.length} data`)}</div>`;
        if (items.length) {
          html += `<div class="hidden overflow-x-auto md:block"><table class="w-full min-w-[980px] border-collapse"><caption class="sr-only">Daftar detail pelanggan cabang</caption><thead class="bg-slate-50"><tr>${["Nama", "No. HP", "No. Tiket", "Layanan", "Waktu", "Status antrean"].map((label) => `<th scope="col" class="${C.TABLE_HEAD}">${esc(label)}</th>`).join("")}</tr></thead><tbody class="divide-y divide-line">${items.map((ticket) => `<tr class="hover:bg-slate-50/70"><td class="${C.TABLE_CELL}"><p class="font-bold text-ink">${esc((ticket.customer_name && ticket.customer_name.trim()) || (ticket.phone && ticket.phone.trim()) || "Pelanggan umum")}</p></td><td class="${C.TABLE_CELL}"><span class="font-mono text-xs font-bold text-navy">${esc((ticket.phone && ticket.phone.trim()) || "-")}</span></td><td class="${C.TABLE_CELL}"><span class="font-black text-navy">${esc(ticket.ticket_code)}</span></td><td class="${C.TABLE_CELL}"><span class="font-bold text-ink">${esc(ticket.service.name)}</span><span class="ml-1.5 text-xs font-bold text-muted">(${esc(ticket.service.code)})</span></td><td class="${C.TABLE_CELL}"><p class="font-bold">${esc(R.formatTime(ticket.queued_at))}</p><p class="text-xs text-muted">${esc(R.formatDate(ticket.ticket_date))}</p></td><td class="${C.TABLE_CELL}">${R.ticketBadgeHtml(ticket.status)}</td></tr>`).join("")}</tbody></table></div><div class="divide-y divide-line md:hidden">${items.map((ticket) => `<article class="space-y-3 p-5"><div class="flex items-start justify-between gap-3"><div><p class="font-black text-ink">${esc((ticket.customer_name && ticket.customer_name.trim()) || (ticket.phone && ticket.phone.trim()) || "Pelanggan umum")}</p><p class="font-mono text-xs font-bold text-muted">${esc((ticket.phone && ticket.phone.trim()) || "-")}</p></div>${R.ticketBadgeHtml(ticket.status)}</div><dl class="grid grid-cols-2 gap-3 text-sm"><div><dt class="text-xs text-muted">No. Tiket</dt><dd class="font-black text-navy">${esc(ticket.ticket_code)}</dd></div><div><dt class="text-xs text-muted">Layanan</dt><dd class="font-bold">${esc(ticket.service.name)} (${esc(ticket.service.code)})</dd></div><div><dt class="text-xs text-muted">Waktu</dt><dd class="font-bold">${esc(R.formatTime(ticket.queued_at))} · ${esc(R.formatDate(ticket.ticket_date))}</dd></div></dl></article>`).join("")}</div>`;
        } else {
          html += C.empty("users", "Belum ada data pelanggan", "Pelanggan yang memasukkan nama atau no. HP saat mengambil antrean di cabang ini akan tampil di sini.", C.button({ variant: "outline", size: "sm", icon: "refresh", label: "Muat ulang", attrs: "data-cust-reload" }));
        }
      }
      html += `</section></div>`;
      paint(container, html);
    }

    container.addEventListener("click", (event) => {
      if (event.target.closest("[data-cust-refresh]")) void load(true);
      else if (event.target.closest("[data-cust-retry]") || event.target.closest("[data-cust-reload]")) void load(false);
    });
    container.addEventListener("input", (event) => {
      if (event.target.id === "customer-search") {
        search = event.target.value;
        if (searchTimer) clearTimeout(searchTimer);
        searchTimer = setTimeout(() => { void load(false); }, 0);
      }
    });
    container.addEventListener("change", (event) => {
      if (event.target.id === "customer-tx-filter") { txFilter = event.target.value; render(); }
    });
    const onVisibility = () => { if (document.visibilityState === "visible") void load(true); };
    document.addEventListener("visibilitychange", onVisibility);
    if (branch && branch.code) {
      socket = R.useQueueSocket(`display.${branch.code}`, (message) => {
        if (message && !["connected", "pong"].includes(message.event)) void load(true);
      }, { pollInterval: 60000, fallback: () => load(true) });
    }

    void load(false);
    return { destroy() { destroyed = true; reqId++; if (socket) socket.close(); if (searchTimer) clearTimeout(searchTimer); document.removeEventListener("visibilitychange", onVisibility); } };
  }

  function mountServices(container, ctx) {
    let data = null;
    let loading = true;
    let refreshing = false;
    let error = null;
    let reqId = 0;
    let destroyed = false;
    let notice = null;
    let editing = null;
    let draft = { duration: "", active: true };
    let saving = false;
    let formError = null;

    async function load(background) {
      const id = ++reqId;
      error = null;
      if (background && data !== null) refreshing = true; else loading = true;
      render();
      try {
        const result = await R.api.adminServices();
        if (id !== reqId || destroyed) return;
        data = result;
      } catch (failure) {
        if (id === reqId && !destroyed) error = failure;
      } finally {
        if (id === reqId && !destroyed) { loading = false; refreshing = false; render(); }
      }
    }

    function closeModal() {
      if (saving) return;
      editing = null;
      formError = null;
      ctx.modal.close();
      render();
    }

    function renderModal() {
      if (destroyed || !editing) { if (!editing && ctx.modal.open) ctx.modal.close(); return; }
      const service = editing;
      const spec = {
        title: `Atur ${service.name}`,
        description: `${service.code} · Nama dan kode mengikuti katalog standar REI.`,
        body: `<form id="service-form" class="space-y-5">${formError ? C.alert("danger", esc(formError)) : ""}${C.field({ label: "Durasi rata-rata", htmlFor: "service-duration", required: true, hint: "1-240 menit", children: C.input({ id: "service-duration", type: "number", min: 1, max: 240, step: 1, value: draft.duration, required: true }) })}${C.checkbox({ id: "service-active", checked: draft.active, label: "Layanan aktif", description: "Layanan nonaktif tidak dapat dipilih pelanggan, tetapi riwayatnya tetap tersimpan." })}</form>`,
        footer: `${C.button({ variant: "outline", label: "Batal", disabled: saving, attrs: "data-modal-close" })}${C.button({ type: "submit", icon: "check", label: "Simpan layanan", loading: saving, attrs: 'form="service-form"' })}`,
        onClose: closeModal,
        onEscape: closeModal,
      };
      ctx.modal.render(spec, `service-${service.id}-${saving}-${formError || ""}`);
    }

    function render() {
      if (destroyed) return;
      let html = `<div>${C.pageHeader({ eyebrow: "Katalog pelayanan", title: "Layanan", description: "Empat layanan standar REI. Atur estimasi durasi dan ketersediaan tanpa mengubah kode atau nama.", actions: C.refreshButton(refreshing, "data-svc-refresh") })}${C.noticeAlert(notice, "data-svc-notice-dismiss")}${C.alert("info", "Katalog dikunci pada BELI, JUAL, CEK BARANG, dan TANYA HARGA. Layanan nonaktif tidak muncul di kiosk maupun WhatsApp.", null, "mb-5")}<section class="${C.CARD_BASE} overflow-hidden">`;
      if (loading) {
        html += C.loading("Memuat layanan...");
      } else if (error && !data) {
        html += `<div class="p-6">${C.errorState(error, "data-svc-retry")}</div>`;
      } else if (data) {
        if (error) html += C.alert("danger", `Data terakhir masih ditampilkan. ${esc(R.errorMessage(error))}`, null, "m-5");
        if (data.length) {
          html += `<div class="hidden overflow-x-auto md:block"><table class="w-full min-w-[600px] border-collapse"><caption class="sr-only">Daftar layanan standar</caption><thead class="bg-slate-50"><tr>${["Kode", "Nama layanan", "Durasi", "Status", "Aksi"].map((label) => `<th scope="col" class="${C.TABLE_HEAD}">${esc(label)}</th>`).join("")}</tr></thead><tbody class="divide-y divide-line">${data.map((service) => `<tr class="hover:bg-slate-50/70"><td class="${C.TABLE_CELL}">${R.badgeHtml("gold", esc(service.code))}</td><td class="${C.TABLE_CELL} font-extrabold">${esc(service.name)}</td><td class="${C.TABLE_CELL}">${esc(service.avg_duration_minutes)} menit</td><td class="${C.TABLE_CELL}">${C.activeBadge(service.active)}</td><td class="${C.TABLE_CELL}">${C.button({ variant: "outline", size: "sm", icon: "edit", label: "Atur layanan", attrs: `data-svc-edit="${esc(service.id)}"` })}</td></tr>`).join("")}</tbody></table></div><div class="divide-y divide-line md:hidden">${data.map((service) => `<article class="space-y-4 p-5"><div class="flex items-start justify-between gap-3"><div>${R.badgeHtml("gold", esc(service.code))}<h3 class="mt-2 font-black">${esc(service.name)}</h3></div>${C.activeBadge(service.active)}</div><div class="text-sm"><p class="text-xs text-muted">Estimasi durasi</p><p class="font-bold">${esc(service.avg_duration_minutes)} menit</p></div>${C.button({ variant: "outline", size: "sm", icon: "edit", label: "Atur layanan", className: "w-full", attrs: `data-svc-edit="${esc(service.id)}"` })}</article>`).join("")}</div>`;
        } else {
          html += C.empty("route", "Layanan standar belum tersedia", "Jalankan bootstrap backend untuk membuat BELI, JUAL, CEK BARANG, dan TANYA HARGA.");
        }
      }
      html += `</section></div>`;
      paint(container, html);
    }

    const onModalInput = (event) => {
      if (!editing) return;
      if (event.target.id === "service-duration") draft.duration = event.target.value;
      else if (event.target.id === "service-active") draft.active = event.target.checked;
    };
    const onModalSubmit = async (event) => {
      if (event.target.id !== "service-form" || !editing) return;
      event.preventDefault();
      const duration = Number(draft.duration);
      if (!Number.isInteger(duration) || duration < 1 || duration > 240) {
        formError = "Durasi harus berupa angka bulat 1-240 menit.";
        renderModal();
        return;
      }
      saving = true;
      formError = null;
      renderModal();
      try {
        await R.api.updateService(editing.id, { avg_duration_minutes: duration, active: draft.active });
        const name = editing.name;
        editing = null;
        saving = false;
        ctx.modal.close();
        notice = { tone: "success", message: `Layanan ${name} berhasil diperbarui.` };
        void load(true);
      } catch (failure) {
        saving = false;
        formError = R.errorMessage(failure);
        renderModal();
      }
    };

    container.addEventListener("click", (event) => {
      if (event.target.closest("[data-svc-refresh]")) void load(true);
      else if (event.target.closest("[data-svc-retry]")) void load(false);
      else if (event.target.closest("[data-svc-notice-dismiss]")) { notice = null; render(); }
      else {
        const edit = event.target.closest("[data-svc-edit]");
        if (edit && data) {
          editing = data.find((s) => String(s.id) === edit.getAttribute("data-svc-edit")) || null;
          if (editing) {
            draft = { duration: String(editing.avg_duration_minutes), active: editing.active };
            formError = null;
            renderModal();
          }
        }
      }
    });
    ctx.modal.host.addEventListener("input", onModalInput);
    ctx.modal.host.addEventListener("change", onModalInput);
    ctx.modal.host.addEventListener("submit", onModalSubmit);

    void load(false);
    return { destroy() { destroyed = true; reqId++; ctx.modal.host.removeEventListener("input", onModalInput); ctx.modal.host.removeEventListener("change", onModalInput); ctx.modal.host.removeEventListener("submit", onModalSubmit); ctx.modal.close(); } };
  }

  function mountCounters(container, ctx) {
    const isSuperadmin = ctx.session.role === "superadmin";
    const branchId = ctx.branchId;
    let data = null;
    let loading = true;
    let refreshing = false;
    let error = null;
    let sourceData = null;
    let sourceError = null;
    let services = null;
    let servicesError = null;
    let reqId = 0;
    let destroyed = false;
    let notice = null;
    let formOpen = false;
    let editing = null;
    let deleting = null;
    let deleteLoading = false;
    let draft = { name: "", serviceId: "", active: true };
    let saving = false;
    let formError = null;

    const canManage = () => isSuperadmin && sourceData && sourceData.source === "local";

    async function load(background) {
      const id = ++reqId;
      error = null;
      if (background && data !== null) refreshing = true; else loading = true;
      render();
      try {
        const result = await R.api.adminCounters(branchId);
        if (id !== reqId || destroyed) return;
        data = result;
      } catch (failure) {
        if (id === reqId && !destroyed) error = failure;
      } finally {
        if (id === reqId && !destroyed) { loading = false; refreshing = false; render(); }
      }
    }
    async function loadSource() {
      sourceError = null;
      try {
        const result = await R.api.adminCounterSource(branchId);
        if (destroyed) return;
        sourceData = result;
      } catch (failure) {
        if (destroyed) return;
        sourceError = failure;
      }
      render();
      renderModal();
    }
    async function loadServices() {
      servicesError = null;
      try {
        const result = await R.api.adminServices(branchId);
        if (destroyed) return;
        services = result;
      } catch (failure) {
        if (destroyed) return;
        servicesError = failure;
      }
      render();
      renderModal();
    }

    function closeForm() {
      if (saving) return;
      formOpen = false;
      editing = null;
      formError = null;
      ctx.modal.close();
      render();
    }
    function closeDelete() {
      if (deleteLoading) return;
      deleting = null;
      ctx.modal.close();
      render();
    }

    function renderModal() {
      if (destroyed) return;
      if (deleting) {
        const spec = {
          title: `Hapus ${deleting.name || "counter"}?`,
          description: "Counter yang masih memiliki riwayat tiket atau penugasan staf tidak dapat dihapus. Nonaktifkan counter sebagai alternatif.",
          size: "sm",
          body: C.alert("warning", "Tindakan ini tidak dapat dibatalkan. Pastikan data yang dipilih sudah benar."),
          footer: `${C.button({ variant: "outline", label: "Batal", disabled: deleteLoading, attrs: "data-modal-close" })}${C.button({ variant: "danger", icon: "trash", label: "Hapus", loading: deleteLoading, attrs: "data-counter-delete-confirm" })}`,
          onClose: closeDelete,
          onEscape: closeDelete,
        };
        ctx.modal.render(spec, `counter-delete-${deleting.id}-${deleteLoading}`);
        return;
      }
      if (canManage() && formOpen) {
        const counter = editing;
        const serviceOptions = [{ value: "", label: "Tanpa layanan" }, ...(services || []).map((s) => ({ value: s.id, label: `${s.code} · ${s.name}${s.active ? "" : " (nonaktif)"}` }))];
        const spec = {
          title: counter ? "Ubah counter" : "Tambah counter",
          description: "Counter dapat digunakan tanpa layanan khusus.",
          body: `<form id="counter-form" class="space-y-5">${formError ? C.alert("danger", esc(formError)) : ""}${C.field({ label: "Nama counter", htmlFor: "counter-name", required: true, children: C.input({ id: "counter-name", value: draft.name, maxLength: 80, placeholder: "Contoh: Counter 1", required: true }) })}${C.field({ label: "Layanan", htmlFor: "counter-service", hint: "Pilih tanpa layanan jika counter menangani berbagai layanan.", children: C.select({ id: "counter-service", value: draft.serviceId, options: serviceOptions }) })}${C.checkbox({ id: "counter-active", checked: draft.active, label: "Counter aktif", description: "Counter nonaktif tidak dapat dipilih untuk melayani antrian." })}</form>`,
          footer: `${C.button({ variant: "outline", label: "Batal", disabled: saving, attrs: "data-modal-close" })}${C.button({ type: "submit", icon: "check", label: "Simpan counter", loading: saving, attrs: 'form="counter-form"' })}`,
          onClose: closeForm,
          onEscape: closeForm,
        };
        ctx.modal.render(spec, `counter-form-${counter ? counter.id : "new"}-${saving}-${formError || ""}`);
        return;
      }
      if (ctx.modal.open) ctx.modal.close();
    }

    function render() {
      if (destroyed) return;
      const visible = data ? (isSuperadmin ? data : data.filter((c) => c.active)) : null;
      let description = isSuperadmin
        ? (sourceData && sourceData.source === "monitor_cs" ? "Counter dikelola melalui Monitor-CS dan disinkronkan otomatis." : "Kelola counter dan tentukan layanan yang ditangani oleh masing-masing counter.")
        : "Daftar counter aktif yang tersedia pada cabang ini.";
      let html = `<div>${C.pageHeader({ eyebrow: "Titik pelayanan", title: "Counter", description, actions: `${C.refreshButton(refreshing, "data-ctr-refresh")}${canManage() ? C.button({ icon: "plus", label: "Tambah counter", attrs: "data-ctr-add" }) : ""}` })}${C.noticeAlert(notice, "data-ctr-notice-dismiss")}${sourceError ? C.alert("danger", "Sumber counter tidak dapat diperiksa. Pengelolaan counter dinonaktifkan sampai status Monitor-CS berhasil dimuat.", null, "mb-4") : ""}${isSuperadmin && sourceData && sourceData.source === "monitor_cs" ? C.alert("info", "Tambah, ubah, dan hapus counter dilakukan di Monitor-CS. Perubahan akan muncul setelah sinkronisasi.", null, "mb-4") : ""}${servicesError ? C.alert("danger", "Daftar layanan belum dapat dimuat. Pilihan layanan pada formulir mungkin kosong.", null, "mb-4") : ""}<section class="${C.CARD_BASE} overflow-hidden">`;
      if (loading) {
        html += C.loading("Memuat counter...");
      } else if (error && !data) {
        html += `<div class="p-6">${C.errorState(error, "data-ctr-retry")}</div>`;
      } else if (visible) {
        if (error) html += C.alert("danger", `Data terakhir masih ditampilkan. ${esc(R.errorMessage(error))}`, null, "m-5");
        if (visible.length) {
          const heads = canManage() ? ["Nama counter", "Layanan", "Status", "Aksi"] : ["Nama counter", "Layanan", "Status"];
          html += `<div class="hidden overflow-x-auto md:block"><table class="w-full min-w-[700px] border-collapse"><caption class="sr-only">Daftar counter</caption><thead class="bg-slate-50"><tr>${heads.map((l) => `<th scope="col" class="${C.TABLE_HEAD}">${esc(l)}</th>`).join("")}</tr></thead><tbody class="divide-y divide-line">${visible.map((counter) => `<tr class="hover:bg-slate-50/70"><td class="${C.TABLE_CELL} font-extrabold"><span class="mr-2 inline-flex h-8 w-8 items-center justify-center rounded-lg bg-brand-soft text-brand">${R.icon("desktop")}</span>${esc(counter.name)}</td><td class="${C.TABLE_CELL}">${counter.service ? `<p class="font-bold">${esc(counter.service.name)}</p><p class="text-xs text-muted">${esc(counter.service.code)}</p>` : `<span class="text-muted">Tanpa layanan</span>`}</td><td class="${C.TABLE_CELL}">${C.activeBadge(counter.active)}</td>${canManage() ? `<td class="${C.TABLE_CELL}"><div class="flex gap-2">${C.button({ variant: "outline", size: "sm", icon: "edit", label: "Ubah", attrs: `data-ctr-edit="${esc(counter.id)}"` })}${C.button({ variant: "ghost", size: "sm", icon: "trash", label: "Hapus", className: "text-red-600 hover:bg-red-50", attrs: `data-ctr-delete="${esc(counter.id)}"` })}</div></td>` : ""}</tr>`).join("")}</tbody></table></div><div class="divide-y divide-line md:hidden">${visible.map((counter) => `<article class="space-y-4 p-5"><div class="flex items-start justify-between gap-3"><div><h3 class="font-black">${esc(counter.name)}</h3><p class="mt-1 text-xs text-muted">${esc(counter.service ? counter.service.name : "Tanpa layanan")}</p></div>${C.activeBadge(counter.active)}</div>${canManage() ? `<div class="grid grid-cols-2 gap-2">${C.button({ variant: "outline", size: "sm", icon: "edit", label: "Ubah", attrs: `data-ctr-edit="${esc(counter.id)}"` })}${C.button({ variant: "ghost", size: "sm", icon: "trash", label: "Hapus", className: "text-red-600 hover:bg-red-50", attrs: `data-ctr-delete="${esc(counter.id)}"` })}</div>` : ""}</article>`).join("")}</div>`;
        } else {
          html += C.empty("desktop", "Belum ada counter aktif", canManage() ? "Tambahkan counter untuk mulai melayani antrian." : "Belum ada counter aktif pada cabang ini.", canManage() ? C.button({ icon: "plus", label: "Tambah counter", attrs: "data-ctr-add" }) : "");
        }
      }
      html += `</section></div>`;
      paint(container, html);
      renderModal();
    }

    async function remove() {
      if (!deleting) return;
      deleteLoading = true;
      notice = null;
      render();
      renderModal();
      try {
        await R.api.deleteCounter(deleting.id, branchId);
        notice = { tone: "success", message: `Counter ${deleting.name} berhasil dihapus.` };
        deleting = null;
        deleteLoading = false;
        ctx.modal.close();
        render();
        await load(true);
      } catch (failure) {
        notice = { tone: "danger", message: R.errorMessage(failure) };
        deleteLoading = false;
        deleting = null;
        ctx.modal.close();
        render();
      }
    }

    const onModalInput = (event) => {
      if (!formOpen) return;
      if (event.target.id === "counter-name") draft.name = event.target.value;
      else if (event.target.id === "counter-service") draft.serviceId = event.target.value;
      else if (event.target.id === "counter-active") draft.active = event.target.checked;
    };
    const onModalSubmit = async (event) => {
      if (event.target.id !== "counter-form" || !formOpen) return;
      event.preventDefault();
      const name = draft.name.trim();
      if (name.length < 2 || name.length > 80) {
        formError = "Nama counter harus 2-80 karakter.";
        renderModal();
        return;
      }
      saving = true;
      formError = null;
      renderModal();
      const body = { name, service_id: draft.serviceId || null, active: draft.active };
      try {
        if (editing) await R.api.updateCounter(editing.id, body, branchId);
        else await R.api.createCounter(body, branchId);
        const message = `Counter ${name} berhasil ${editing ? "diperbarui" : "ditambahkan"}.`;
        editing = null;
        formOpen = false;
        saving = false;
        ctx.modal.close();
        notice = { tone: "success", message };
        void load(true);
      } catch (failure) {
        saving = false;
        formError = R.errorMessage(failure);
        renderModal();
      }
    };

    container.addEventListener("click", (event) => {
      if (event.target.closest("[data-ctr-refresh]")) void load(true);
      else if (event.target.closest("[data-ctr-retry]")) void load(false);
      else if (event.target.closest("[data-ctr-notice-dismiss]")) { notice = null; render(); }
      else if (event.target.closest("[data-ctr-add]")) {
        if (!canManage()) return;
        editing = null;
        draft = { name: "", serviceId: "", active: true };
        formError = null;
        formOpen = true;
        renderModal();
      } else {
        const edit = event.target.closest("[data-ctr-edit]");
        const del = event.target.closest("[data-ctr-delete]");
        if (edit && data) {
          editing = data.find((c) => String(c.id) === edit.getAttribute("data-ctr-edit")) || null;
          if (editing) {
            const sid = editing.service_id != null ? editing.service_id : editing.service && editing.service.id;
            draft = { name: editing.name || "", serviceId: sid == null ? "" : String(sid), active: editing.active !== false };
            formError = null;
            formOpen = true;
            renderModal();
          }
        } else if (del && data) {
          deleting = data.find((c) => String(c.id) === del.getAttribute("data-ctr-delete")) || null;
          if (deleting) renderModal();
        }
      }
    });
    const onModalClick = (event) => {
      if (event.target.closest("[data-counter-delete-confirm]")) void remove();
    };
    ctx.modal.host.addEventListener("click", onModalClick);
    ctx.modal.host.addEventListener("input", onModalInput);
    ctx.modal.host.addEventListener("change", onModalInput);
    ctx.modal.host.addEventListener("submit", onModalSubmit);

    void loadSource();
    void loadServices();
    void load(false);
    return { destroy() { destroyed = true; reqId++; ctx.modal.host.removeEventListener("click", onModalClick); ctx.modal.host.removeEventListener("input", onModalInput); ctx.modal.host.removeEventListener("change", onModalInput); ctx.modal.host.removeEventListener("submit", onModalSubmit); ctx.modal.close(); } };
  }

  function mountStaff(container, ctx) {
    const currentUser = ctx.session;
    const isSuperadmin = currentUser.role === "superadmin";
    let data = null;
    let loading = true;
    let refreshing = false;
    let error = null;
    let counters = null;
    let countersError = null;
    let directory = null;
    let directoryLoading = true;
    let directoryRefreshing = false;
    let directoryError = null;
    let empSearch = "";
    let reqId = 0;
    let dirReqId = 0;
    let destroyed = false;
    let notice = null;
    let formOpen = false;
    let editing = null;
    let deleting = null;
    let deleteLoading = false;
    let togglingId = null;
    let draft = { name: "", email: "", password: "", role: "staff", counterId: "", active: true };
    let saving = false;
    let formError = null;

    const sameId = (a, b) => String(a) === String(b);
    const visibleStaff = () => (data || []).filter((staff) => (staff.email || "").toLowerCase().endsWith("@monitor-cs.local"));
    const activeAdmins = () => visibleStaff().filter((staff) => staff.role === "admin" && staff.active).length;
    const counterName = (staff, fallback) => {
      const found = (counters || []).find((c) => sameId(c.id, staff.counter_id == null ? "" : staff.counter_id));
      return found ? found.name : fallback;
    };
    const lockedForDelete = (staff) => !isSuperadmin || sameId(staff.id, currentUser.id) || (staff.role === "admin" && staff.active && activeAdmins() <= 1);
    const deleteReason = (staff) => sameId(staff.id, currentUser.id) ? "Akun sendiri tidak dapat dihapus." : staff.role === "admin" && staff.active && activeAdmins() <= 1 ? "Minimal satu admin aktif harus tersisa." : "";

    async function load(background) {
      const id = ++reqId;
      error = null;
      if (background && data !== null) refreshing = true; else loading = true;
      render();
      try {
        const result = await R.api.adminStaff();
        if (id !== reqId || destroyed) return;
        data = result;
      } catch (failure) {
        if (id === reqId && !destroyed) error = failure;
      } finally {
        if (id === reqId && !destroyed) { loading = false; refreshing = false; render(); }
      }
    }
    async function loadDirectory(background) {
      const id = ++dirReqId;
      directoryError = null;
      if (background && directory !== null) directoryRefreshing = true; else directoryLoading = true;
      render();
      try {
        const result = await R.api.adminStaffDirectory();
        if (id !== dirReqId || destroyed) return;
        directory = result;
      } catch (failure) {
        if (id === dirReqId && !destroyed) directoryError = failure;
      } finally {
        if (id === dirReqId && !destroyed) { directoryLoading = false; directoryRefreshing = false; render(); }
      }
    }
    async function loadCounters() {
      countersError = null;
      try {
        const result = await R.api.adminCounters();
        if (destroyed) return;
        counters = result;
      } catch (failure) {
        if (destroyed) return;
        countersError = failure;
      }
      render();
      renderModal();
    }

    function closeForm() {
      if (saving) return;
      formOpen = false;
      editing = null;
      formError = null;
      ctx.modal.close();
      render();
    }
    function closeDelete() {
      if (deleteLoading) return;
      deleting = null;
      ctx.modal.close();
      render();
    }

    function renderModal() {
      if (destroyed) return;
      if (deleting) {
        const spec = {
          title: `Hapus akun ${deleting.name || "staf"}?`,
          description: "Akun akan dihapus permanen. Pastikan tidak ada akses aktif yang masih membutuhkan akun ini.",
          size: "sm",
          body: C.alert("warning", "Tindakan ini tidak dapat dibatalkan. Pastikan data yang dipilih sudah benar."),
          footer: `${C.button({ variant: "outline", label: "Batal", disabled: deleteLoading, attrs: "data-modal-close" })}${C.button({ variant: "danger", icon: "trash", label: "Hapus", loading: deleteLoading, attrs: "data-staff-delete-confirm" })}`,
          onClose: closeDelete,
          onEscape: closeDelete,
        };
        ctx.modal.render(spec, `staff-delete-${deleting.id}-${deleteLoading}`);
        return;
      }
      if (formOpen) {
        const staff = editing;
        const isSelf = staff ? sameId(staff.id, currentUser.id) : false;
        const isLastAdmin = Boolean(staff && staff.role === "admin" && staff.active && activeAdmins() <= 1);
        const isBranchRestricted = currentUser.role !== "superadmin";
        const roleLocked = isSelf || isLastAdmin || isBranchRestricted;
        const activeLocked = isSelf || isLastAdmin;
        const roleHint = roleLocked ? "Peran terkunci untuk melindungi akses administrator." : undefined;
        const activeDesc = activeLocked ? "Status aktif akun ini tidak dapat diubah dari formulir." : "Akun nonaktif tidak dapat masuk ke sistem.";
        const counterOptions = [{ value: "", label: "Tidak ditugaskan" }, ...(counters || []).map((c) => ({ value: c.id, label: `${c.name}${c.active ? "" : " (nonaktif)"}` }))];
        const spec = {
          title: staff ? "Ubah akun staf" : "Tambah staf",
          description: staff ? "Email tidak dapat diubah. Kosongkan kata sandi baru jika tidak ingin menggantinya." : "Buat akun dengan kata sandi minimal 10 karakter.",
          size: "lg",
          body: `<form id="staff-form" class="space-y-5">${formError ? C.alert("danger", esc(formError)) : ""}${isSelf ? C.alert("warning", "Anda sedang mengedit akun sendiri. Peran dan status aktif akun tidak dapat diubah dari formulir ini.") : ""}${isLastAdmin ? C.alert("warning", "Ini adalah administrator aktif terakhir. Peran dan status aktif harus tetap dipertahankan.") : ""}${C.field({ label: "Nama lengkap", htmlFor: "staff-name", required: !isBranchRestricted, hint: isBranchRestricted ? "Nama disinkronkan dari pusat dan tidak dapat diubah." : undefined, children: C.input({ id: "staff-name", value: draft.name, disabled: isBranchRestricted, maxLength: 120, autoComplete: "name", placeholder: "Nama lengkap", required: !isBranchRestricted }) })}${C.field({ label: "Email", htmlFor: "staff-email", required: !staff, hint: staff ? "Email tidak dapat diubah." : undefined, children: C.input({ id: "staff-email", type: "email", value: draft.email, disabled: Boolean(staff), autoComplete: "email", placeholder: "nama@instansi.id", required: !staff }) })}<div class="grid gap-4 sm:grid-cols-2">${C.field({ label: staff ? "Kata sandi baru" : "Kata sandi", htmlFor: "staff-password", required: !staff, hint: staff ? "Kosongkan jika tidak ingin mengganti kata sandi." : "Minimal 10 karakter.", children: C.input({ id: "staff-password", type: "password", value: draft.password, minLength: staff ? undefined : 10, maxLength: 200, autoComplete: "new-password", placeholder: staff ? "Kosongkan untuk mempertahankan" : "Minimal 10 karakter", required: !staff }) })}${C.field({ label: "Peran", htmlFor: "staff-role", required: true, hint: roleHint, children: C.select({ id: "staff-role", value: draft.role, disabled: roleLocked, options: [{ value: "staff", label: "Staf" }, { value: "admin", label: "Administrator" }] }) })}</div>${C.field({ label: "Counter", htmlFor: "staff-counter", hint: "Penugasan counter bersifat opsional.", children: C.select({ id: "staff-counter", value: draft.counterId, options: counterOptions }) })}${C.checkbox({ id: "staff-active", checked: draft.active, disabled: activeLocked, label: "Akun aktif", description: activeDesc })}</form>`,
          footer: `${C.button({ variant: "outline", label: "Batal", disabled: saving, attrs: "data-modal-close" })}${C.button({ type: "submit", icon: "check", label: "Simpan akun", loading: saving, attrs: 'form="staff-form"' })}`,
          onClose: closeForm,
          onEscape: closeForm,
        };
        ctx.modal.render(spec, `staff-form-${staff ? staff.id : "new"}-${saving}-${formError || ""}`);
        return;
      }
      if (ctx.modal.open) ctx.modal.close();
    }

    function render() {
      if (destroyed) return;
      const staffList = visibleStaff();
      let html = `<div>${C.pageHeader({ eyebrow: "Akses pengguna", title: "Staf", description: isSuperadmin ? "Kelola kata sandi, status aktif, dan penugasan counter staf cabang." : "Daftar staf Monitoring CS dan direktori karyawan cabang (sinkron otomatis dari pusat).", actions: `${C.refreshButton(refreshing, "data-staff-refresh")}${isSuperadmin ? C.button({ icon: "plus", label: "Tambah staf", attrs: "data-staff-add" }) : ""}` })}${C.noticeAlert(notice, "data-staff-notice-dismiss")}${countersError ? C.alert("danger", "Daftar counter belum dapat dimuat. Penugasan counter pada formulir mungkin kosong.", null, "mb-4") : ""}<section class="${C.CARD_BASE} overflow-hidden">`;
      if (loading) {
        html += C.loading("Memuat staf...");
      } else if (error && !data) {
        html += `<div class="p-6">${C.errorState(error, "data-staff-retry")}</div>`;
      } else if (data) {
        if (error) html += C.alert("danger", `Data terakhir masih ditampilkan. ${esc(R.errorMessage(error))}`, null, "m-5");
        if (staffList.length) {
          const heads = isSuperadmin ? ["Nama", "Peran", "Counter", "Status", "Aksi"] : ["Nama", "Peran", "Counter", "Status"];
          html += `<div class="hidden overflow-x-auto lg:block"><table class="w-full min-w-[900px] border-collapse"><caption class="sr-only">Daftar akun staf</caption><thead class="bg-slate-50"><tr>${heads.map((l) => `<th scope="col" class="${C.TABLE_HEAD}">${esc(l)}</th>`).join("")}</tr></thead><tbody class="divide-y divide-line">${staffList.map((staff) => {
            const locked = lockedForDelete(staff);
            const isSelf = sameId(staff.id, currentUser.id);
            const toggleDisabled = (isSelf || (staff.role === "admin" && staff.active && activeAdmins() <= 1)) && staff.active;
            const roleBadge = R.badgeHtml(staff.role === "admin" ? "gold" : "info", `${R.icon(staff.role === "admin" ? "userShield" : "user")}${staff.role === "admin" ? "Administrator" : "Staf"}`);
            return `<tr class="hover:bg-slate-50/70"><td class="${C.TABLE_CELL}"><p class="font-extrabold">${esc(staff.name)}</p>${isSelf ? '<p class="text-[11px] font-bold text-brand">Akun Anda</p>' : ""}</td><td class="${C.TABLE_CELL}">${roleBadge}</td><td class="${C.TABLE_CELL}">${esc(counterName(staff, "Tidak ditugaskan"))}</td><td class="${C.TABLE_CELL}">${C.activeBadge(staff.active)}</td>${isSuperadmin ? `<td class="${C.TABLE_CELL}"><div class="flex flex-nowrap items-center gap-1.5 whitespace-nowrap">${C.button({ variant: staff.active ? "outline" : "primary", size: "sm", label: staff.active ? "Nonaktifkan" : "Aktifkan", loading: togglingId === String(staff.id), disabled: toggleDisabled, attrs: `data-staff-toggle="${esc(staff.id)}"` })}${C.button({ variant: "outline", size: "sm", icon: "edit", label: "Ubah", attrs: `data-staff-edit="${esc(staff.id)}"` })}${C.button({ variant: "ghost", size: "sm", icon: "trash", label: "Hapus", disabled: locked, className: "text-red-600 hover:bg-red-50", attrs: `data-staff-delete="${esc(staff.id)}" title="${esc(deleteReason(staff))}"` })}</div>${locked ? `<p class="mt-1 max-w-56 text-[11px] text-muted">${esc(deleteReason(staff))}</p>` : ""}</td>` : ""}</tr>`;
          }).join("")}</tbody></table></div><div class="divide-y divide-line lg:hidden">${staffList.map((staff) => {
            const locked = lockedForDelete(staff);
            const isSelf = sameId(staff.id, currentUser.id);
            const toggleDisabled = (isSelf || (staff.role === "admin" && staff.active && activeAdmins() <= 1)) && staff.active;
            return `<article class="space-y-4 p-5"><div class="flex items-start justify-between gap-3"><div><h3 class="font-black">${esc(staff.name)}</h3></div>${C.activeBadge(staff.active)}</div><div class="flex flex-wrap gap-2">${R.badgeHtml(staff.role === "admin" ? "gold" : "info", staff.role === "admin" ? "Administrator" : "Staf")}${R.badgeHtml("neutral", esc(counterName(staff, "Tanpa counter")))}</div>${isSuperadmin ? `<div class="grid grid-cols-3 gap-2">${C.button({ variant: staff.active ? "outline" : "primary", size: "sm", label: staff.active ? "Nonaktifkan" : "Aktifkan", loading: togglingId === String(staff.id), disabled: toggleDisabled, attrs: `data-staff-toggle="${esc(staff.id)}"` })}${C.button({ variant: "outline", size: "sm", icon: "edit", label: "Ubah", attrs: `data-staff-edit="${esc(staff.id)}"` })}${C.button({ variant: "ghost", size: "sm", icon: "trash", label: "Hapus", disabled: locked, className: "text-red-600 hover:bg-red-50", attrs: `data-staff-delete="${esc(staff.id)}"` })}</div>${locked ? `<p class="text-xs text-muted">${esc(deleteReason(staff))}</p>` : ""}` : ""}</article>`;
          }).join("")}</div>`;
        } else {
          html += C.empty("users", "Belum ada staf", isSuperadmin ? "Tambahkan akun administrator atau petugas counter." : "Data staf akan disinkronkan otomatis dari pusat.", isSuperadmin ? C.button({ icon: "plus", label: "Tambah staf", attrs: "data-staff-add" }) : "");
        }
      }
      html += `</section><section class="${C.CARD_BASE} mt-6 overflow-hidden"><div class="flex flex-col gap-3 border-b border-line px-5 py-4 sm:flex-row sm:items-center sm:justify-between sm:px-6"><div><h2 class="font-black text-ink">Data Karyawan Cabang</h2><p class="mt-0.5 text-xs text-muted">Nama dan jabatan karyawan resmi dari direktori karyawan REI.</p></div><div class="flex flex-wrap items-center gap-2">${C.input({ value: empSearch, placeholder: "Cari nama, NIP, atau jabatan...", className: "sm:w-64", attrs: 'data-paint-focus="emp-search" aria-label="Cari karyawan cabang"' })}${C.refreshButton(directoryRefreshing, "data-emp-refresh")}</div></div>`;
      if (directoryLoading) {
        html += C.loading("Memuat data karyawan...");
      } else if (directoryError && !directory) {
        html += `<div class="p-6">${C.errorState(directoryError, "data-emp-retry")}</div>`;
      } else {
        const term = empSearch.trim().toLowerCase();
        const employees = ((directory && directory.items) || []).filter((emp) => {
          if (!term) return true;
          return [emp.nip, emp.name, emp.position, emp.sub_division, emp.company].some((v) => (v || "").toLowerCase().includes(term));
        });
        if (!employees.length) {
          html += C.empty("users", "Data karyawan belum ditemukan", "Pastikan nama cabang cocok dengan data karyawan REI.");
        } else {
          html += `<div class="overflow-x-auto"><table class="w-full min-w-[760px] border-collapse"><caption class="sr-only">Daftar nama dan jabatan karyawan cabang</caption><thead class="bg-slate-50"><tr>${["NIP", "Nama Karyawan", "Jabatan", "Sub Divisi", "Perusahaan"].map((l) => `<th scope="col" class="${C.TABLE_HEAD}">${esc(l)}</th>`).join("")}</tr></thead><tbody class="divide-y divide-line">${employees.map((emp) => `<tr class="hover:bg-slate-50/70"><td class="${C.TABLE_CELL} font-mono text-xs font-bold text-muted">${esc(emp.nip)}</td><td class="${C.TABLE_CELL} font-extrabold">${esc(emp.name)}</td><td class="${C.TABLE_CELL}">${R.badgeHtml((emp.position || "").toLowerCase().includes("head") ? "gold" : "info", esc(emp.position || "-"))}</td><td class="${C.TABLE_CELL}">${esc(emp.sub_division || "-")}</td><td class="${C.TABLE_CELL} text-xs text-muted">${esc(emp.company || "-")}</td></tr>`).join("")}</tbody></table></div>`;
        }
      }
      html += `</section></div>`;
      paint(container, html);
      renderModal();
    }

    async function toggleActive(staff) {
      const nextActive = !staff.active;
      togglingId = String(staff.id);
      notice = null;
      render();
      try {
        await R.api.updateStaff(staff.id, { active: nextActive });
        notice = { tone: "success", message: `${staff.name} berhasil di-${nextActive ? "aktifkan" : "nonaktifkan"}.` };
        void load(true);
      } catch (failure) {
        notice = { tone: "danger", message: R.errorMessage(failure) };
      } finally {
        togglingId = null;
        render();
      }
    }
    async function remove() {
      if (!deleting || lockedForDelete(deleting)) return;
      deleteLoading = true;
      notice = null;
      render();
      renderModal();
      try {
        await R.api.deleteStaff(deleting.id);
        notice = { tone: "success", message: `Akun ${deleting.name} berhasil dihapus.` };
        deleting = null;
        deleteLoading = false;
        ctx.modal.close();
        render();
        await load(true);
      } catch (failure) {
        notice = { tone: "danger", message: R.errorMessage(failure) };
        deleteLoading = false;
        deleting = null;
        ctx.modal.close();
        render();
      }
    }

    const onModalInput = (event) => {
      if (!formOpen) return;
      const t = event.target;
      if (t.id === "staff-name") draft.name = t.value;
      else if (t.id === "staff-email") draft.email = t.value;
      else if (t.id === "staff-password") draft.password = t.value;
      else if (t.id === "staff-role") draft.role = t.value;
      else if (t.id === "staff-counter") draft.counterId = t.value;
      else if (t.id === "staff-active") draft.active = t.checked;
    };
    const onModalSubmit = async (event) => {
      if (event.target.id !== "staff-form" || !formOpen) return;
      event.preventDefault();
      const staff = editing;
      const isBranchRestricted = currentUser.role !== "superadmin";
      const name = draft.name.trim();
      const email = draft.email.trim();
      if (name.length < 2 || name.length > 120) { formError = "Nama harus 2-120 karakter."; renderModal(); return; }
      if (!staff && !/^\S+@\S+\.\S+$/.test(email)) { formError = "Masukkan alamat email yang valid."; renderModal(); return; }
      if ((!staff || draft.password) && (draft.password.length < 10 || draft.password.length > 200)) {
        formError = staff ? "Kata sandi baru minimal 10 karakter." : "Kata sandi minimal 10 karakter.";
        renderModal(); return;
      }
      saving = true;
      formError = null;
      renderModal();
      try {
        if (staff) {
          const body = { counter_id: draft.counterId || null, active: draft.active };
          if (!isBranchRestricted) { body.name = name; body.role = draft.role; }
          if (draft.password) body.password = draft.password;
          await R.api.updateStaff(staff.id, body);
        } else {
          await R.api.createStaff({ name, email, password: draft.password, role: draft.role, counter_id: draft.counterId || null, active: draft.active });
        }
        const message = `Akun ${name} berhasil ${staff ? "diperbarui" : "ditambahkan"}.`;
        editing = null;
        formOpen = false;
        saving = false;
        ctx.modal.close();
        notice = { tone: "success", message };
        void load(true);
      } catch (failure) {
        saving = false;
        formError = R.errorMessage(failure);
        renderModal();
      }
    };

    container.addEventListener("click", (event) => {
      if (event.target.closest("[data-staff-refresh]")) void load(true);
      else if (event.target.closest("[data-emp-refresh]")) void loadDirectory(true);
      else if (event.target.closest("[data-staff-retry]")) void load(false);
      else if (event.target.closest("[data-emp-retry]")) void loadDirectory(true);
      else if (event.target.closest("[data-staff-notice-dismiss]")) { notice = null; render(); }
      else if (event.target.closest("[data-staff-add]")) {
        if (!isSuperadmin) return;
        editing = null;
        draft = { name: "", email: "", password: "", role: "staff", counterId: "", active: true };
        formError = null;
        formOpen = true;
        renderModal();
      } else {
        const toggle = event.target.closest("[data-staff-toggle]");
        const edit = event.target.closest("[data-staff-edit]");
        const del = event.target.closest("[data-staff-delete]");
        const list = visibleStaff();
        if (toggle) {
          const staff = list.find((s) => sameId(s.id, toggle.getAttribute("data-staff-toggle")));
          if (staff) void toggleActive(staff);
        } else if (edit) {
          editing = list.find((s) => sameId(s.id, edit.getAttribute("data-staff-edit"))) || null;
          if (editing) {
            draft = { name: editing.name || "", email: editing.email || "", password: "", role: editing.role === "admin" ? "admin" : "staff", counterId: editing.counter_id == null ? "" : String(editing.counter_id), active: editing.active !== false };
            formError = null;
            formOpen = true;
            renderModal();
          }
        } else if (del && !del.disabled) {
          deleting = list.find((s) => sameId(s.id, del.getAttribute("data-staff-delete"))) || null;
          if (deleting) renderModal();
        }
      }
    });
    container.addEventListener("input", (event) => {
      if (event.target.getAttribute && event.target.getAttribute("data-paint-focus") === "emp-search") {
        empSearch = event.target.value;
        render();
      }
    });
    const onModalClick = (event) => {
      if (event.target.closest("[data-staff-delete-confirm]")) void remove();
    };
    ctx.modal.host.addEventListener("click", onModalClick);
    ctx.modal.host.addEventListener("input", onModalInput);
    ctx.modal.host.addEventListener("change", onModalInput);
    ctx.modal.host.addEventListener("submit", onModalSubmit);

    void loadDirectory(false);
    void loadCounters();
    void load(false);
    return { destroy() { destroyed = true; reqId++; dirReqId++; ctx.modal.host.removeEventListener("click", onModalClick); ctx.modal.host.removeEventListener("input", onModalInput); ctx.modal.host.removeEventListener("change", onModalInput); ctx.modal.host.removeEventListener("submit", onModalSubmit); ctx.modal.close(); } };
  }

  function mountGoldPrices(container, ctx) {
    const branchCode = ctx.session.branch && ctx.session.branch.code ? ctx.session.branch.code : undefined;
    let data = null;
    let loading = true;
    let refreshing = false;
    let error = null;
    let reqId = 0;
    let destroyed = false;
    let lm = null;
    let lmLoading = true;
    let lmRefreshing = false;
    let lmError = null;

    async function load(background) {
      const id = ++reqId;
      error = null;
      if (background && data !== null) refreshing = true; else loading = true;
      render();
      try {
        const result = await R.api.prices(branchCode);
        if (id !== reqId || destroyed) return;
        data = result;
      } catch (failure) {
        if (id === reqId && !destroyed) error = failure;
      } finally {
        if (id === reqId && !destroyed) { loading = false; refreshing = false; render(); }
      }
    }
    async function loadLm(force) {
      if (force) lmRefreshing = true; else lmLoading = true;
      lmError = null;
      render();
      try {
        const result = await R.api.lmReiPrices(force);
        if (destroyed) return;
        lm = result;
      } catch (failure) {
        if (destroyed) return;
        lmError = failure;
      } finally {
        if (!destroyed) { lmLoading = false; lmRefreshing = false; render(); }
      }
    }

    function renderLm() {
      const itemCount = lm && lm.items ? lm.items.length : 0;
      let html = `<section class="${C.CARD_BASE} p-5 sm:p-6"><div class="mb-5 flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-[#ead48e] bg-gradient-to-r from-[#fbf7ec] via-[#f6efd9] to-[#fbf7ec] px-4 py-3.5"><div class="flex items-center gap-3"><span class="flex h-11 w-11 shrink-0 items-center justify-center rounded-xl border border-[#d4af37]/40 bg-white shadow-sm">${R.icon("goldBar", "h-6 w-6")}</span><div><p class="font-black text-[#272A30]">Harga LM Raja Emas Indonesia</p><p class="mt-0.5 text-xs font-semibold text-[#8A6914]">${lm && lm.updated_at ? `Diperbarui: ${esc(R.formatDateTime(lm.updated_at))}` : "Sinkronisasi otomatis dari Google Sheet REI"}</p></div></div><div class="flex items-center gap-2">${R.badgeHtml("gold", `${itemCount} pecahan`)}${C.button({ variant: "outline", size: "sm", icon: "refresh", label: "Segarkan", loading: lmRefreshing, attrs: "data-lm-refresh" })}</div></div>`;
      if (lmError && !lm) {
        html += C.alert("danger", `Gagal memuat harga LM Raja Emas Indonesia: ${esc(R.errorMessage(lmError))}`);
      } else if (lmLoading) {
        html += C.loading("Memuat harga LM Raja Emas Indonesia...");
      } else if (lm && lm.items && lm.items.length) {
        if (lmError) html += C.alert("danger", `Data terakhir masih ditampilkan. ${esc(R.errorMessage(lmError))}`, null, "mb-4");
        html += `<div class="grid gap-3 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-5">${lm.items.map((item) => {
          const isKitkat = item.code === "LMK-20";
          const weightLabel = Number(item.weight_grams).toLocaleString("id-ID", { maximumFractionDigits: 2 });
          return `<div class="flex flex-col justify-between rounded-2xl border px-4 py-3 ${isKitkat ? "border-[#ead48e] bg-gradient-to-br from-[#fbf7ec] to-[#f6efd9] shadow-sm" : "border-line bg-slate-50/70"}"><div><p class="text-xs font-bold ${isKitkat ? "text-[#966E0E]" : "text-muted"}">${esc(isKitkat ? `Kitkat Gold ${weightLabel} gr` : `${item.name} · ${weightLabel} gr`)}</p><p class="font-mono text-[11px] text-muted">${esc(item.code)}</p></div><p class="mt-2 font-mono text-base font-black text-[#371f76] tabular-nums">${esc(String(item.price_format || "").replace(/^Rp\s+/i, "Rp"))}</p></div>`;
        }).join("")}</div>`;
      } else {
        html += C.empty("goldBar", "Harga LM REI belum tersedia", "Data harga LM Raja Emas Indonesia belum tersedia.");
      }
      return html + `</section>`;
    }

    function render() {
      if (destroyed) return;
      let html = `<div class="space-y-5">${C.pageHeader({ eyebrow: "Referensi pelanggan", title: "Harga Emas", description: "Harga jual, harga kami beli, dan harga LM Raja Emas Indonesia sesuai wilayah cabang Anda.", actions: C.refreshButton(refreshing, "data-gold-refresh") })}`;
      if (error && !data) {
        html += C.card(`<div class="p-6">${C.errorState(error, "data-gold-retry")}</div>`);
      } else if (loading) {
        html += C.card(C.loading("Memuat harga emas..."));
      } else if (data) {
        let inner = `<div class="p-5 sm:p-6">${error ? C.alert("danger", `Data terakhir masih ditampilkan. ${esc(R.errorMessage(error))}`, null, "mb-4") : ""}<div class="mb-5 flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-[#D5D7DC] bg-gradient-to-r from-[#ECEEF2] via-[#F5F6F8] to-[#E5E7EB] px-4 py-3.5"><div class="flex items-center gap-3"><span class="flex h-11 w-11 shrink-0 items-center justify-center rounded-xl border border-[#D4AF37]/40 bg-white shadow-sm">${R.icon("goldBar", "h-6 w-6")}</span><div><p class="font-black text-[#272A30]">Harga Emas Wilayah Cabang</p><p class="mt-0.5 text-xs font-semibold text-[#8A6914]">Sumber: ${esc(data.sumber || "API Harga REI")}</p></div></div>${R.badgeHtml("gold", "Diperbarui otomatis")}</div>${C.goldPrices(data, false)}</div>`;
        html += C.card(inner);
      } else {
        html += C.card(C.empty("chart", "Harga belum tersedia", "Data harga emas belum dapat dimuat dari API REI."));
      }
      html += renderLm() + `</div>`;
      paint(container, html);
    }

    container.addEventListener("click", (event) => {
      if (event.target.closest("[data-gold-refresh]")) void load(true);
      else if (event.target.closest("[data-gold-retry]")) void load(false);
      else if (event.target.closest("[data-lm-refresh]")) void loadLm(true);
    });

    void load(false);
    void loadLm(false);
    return { destroy() { destroyed = true; reqId++; } };
  }

  function settingsDraft(settings) {
    const values = {};
    (settings || []).forEach((setting) => { values[setting.key] = setting.value; });
    const str = (key, fallback) => typeof values[key] === "string" ? values[key] : fallback;
    const num = (key, fallback) => typeof values[key] === "number" || typeof values[key] === "string" ? String(values[key]) : String(fallback);
    return {
      business_name: str("business_name", "Sistem Antrian Emas"),
      business_address: str("business_address", ""),
      opening_time: str("opening_time", "08:00").slice(0, 5),
      closing_time: str("closing_time", "17:00").slice(0, 5),
      booking_slot_capacity: num("booking_slot_capacity", 10),
    };
  }

  function mountSettings(container, ctx) {
    const branch = ctx.session.branch;
    let data = null;
    let loading = true;
    let refreshing = false;
    let error = null;
    let reqId = 0;
    let destroyed = false;
    let draft = null;
    let dirty = false;
    let saving = false;
    let saveError = null;
    let notice = null;
    let passwordChangeCount = ctx.session.password_change_count || 0;
    let currentPassword = "";
    let newPassword = "";
    let confirmPassword = "";
    let changingPassword = false;
    let passwordError = null;
    let passwordNotice = null;
    const maxPasswordChanges = 3;

    async function load(background) {
      const id = ++reqId;
      error = null;
      if (background && data !== null) refreshing = true; else loading = true;
      render();
      try {
        const result = await R.api.adminSettings();
        if (id !== reqId || destroyed) return;
        data = result;
        if (!dirty) draft = settingsDraft(result);
      } catch (failure) {
        if (id === reqId && !destroyed) error = failure;
      } finally {
        if (id === reqId && !destroyed) { loading = false; refreshing = false; render(); }
      }
    }

    function render() {
      if (destroyed) return;
      const remaining = Math.max(0, maxPasswordChanges - passwordChangeCount);
      const limitReached = passwordChangeCount >= maxPasswordChanges;
      let html = `<div class="space-y-6">${C.pageHeader({ eyebrow: "Konfigurasi sistem", title: "Pengaturan", description: "Atur identitas cabang, jam operasional, dan keamanan password akun.", actions: C.refreshButton(refreshing, "data-settings-refresh") })}${C.noticeAlert(notice, "data-settings-notice-dismiss")}`;
      if (loading) {
        html += C.card(C.loading("Memuat pengaturan..."));
      } else if (error && !draft) {
        html += C.card(`<div class="p-6">${C.errorState(error, "data-settings-retry")}</div>`);
      } else if (draft) {
        const nameValue = branch && branch.name ? R.formatBranchDisplayName(branch.name) : draft.business_name;
        html += `<form id="settings-form" class="space-y-5">${error ? C.alert("danger", `Pengaturan terakhir masih ditampilkan. ${esc(R.errorMessage(error))}`) : ""}${saveError ? C.alert("danger", esc(saveError)) : ""}<section class="${C.CARD_BASE} p-5 sm:p-6"><div class="mb-5 flex items-start gap-3"><span class="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-brand-soft text-brand">${R.icon("store", "", "lg")}</span><div><h2 class="font-black">Identitas dan jam operasional</h2><p class="mt-1 text-xs text-muted">Informasi ini digunakan pada tampilan publik dan aturan waktu layanan.</p></div></div><div class="grid gap-5 lg:grid-cols-2">${C.field({ label: "Nama cabang", htmlFor: "setting-business-name", hint: "Otomatis mengikuti nama cabang yang aktif.", children: C.input({ id: "setting-business-name", value: nameValue, disabled: true, className: "cursor-not-allowed bg-slate-100 text-muted" }) })}${C.field({ label: "Alamat", htmlFor: "setting-business-address", children: C.textarea({ id: "setting-business-address", value: draft.business_address, rows: 3, placeholder: "Alamat lengkap" }) })}${C.field({ label: "Jam buka", htmlFor: "setting-opening", required: true, children: C.input({ id: "setting-opening", type: "time", value: draft.opening_time, required: true }) })}${C.field({ label: "Jam tutup", htmlFor: "setting-closing", required: true, hint: "Harus setelah jam buka.", children: C.input({ id: "setting-closing", type: "time", value: draft.closing_time, required: true }) })}</div></section><div class="sticky bottom-4 z-20 flex flex-col gap-3 rounded-2xl border border-line bg-white/95 p-4 shadow-lg backdrop-blur sm:flex-row sm:items-center sm:justify-between"><p class="text-xs font-semibold text-muted">Simpan pengaturan operasional cabang.</p>${C.button({ type: "submit", icon: "check", label: "Simpan pengaturan", loading: saving, disabled: loading, className: "sm:min-w-44", attrs: 'form="settings-form"' })}</div></form>`;
      }
      html += `<section class="${C.CARD_BASE} p-5 sm:p-6"><div class="mb-5 flex flex-wrap items-start justify-between gap-3"><div class="flex items-start gap-3"><span class="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-amber-50 text-amber-700">${R.icon("lock", "", "lg")}</span><div><h2 class="font-black">Ubah Password</h2><p class="mt-1 text-xs text-muted">Maksimal 3 kali perubahan password mandiri. Setelah 3 kali, hubungi Admin IT untuk mengubah password.</p></div></div>${R.badgeHtml(limitReached ? "danger" : "info", limitReached ? `Batas tercapai (${maxPasswordChanges}/${maxPasswordChanges})` : `Sisa ${remaining} dari ${maxPasswordChanges} kali`)}</div>${passwordNotice ? C.alert("success", esc(passwordNotice), null, "mb-4") : ""}${passwordError ? C.alert("danger", esc(passwordError), null, "mb-4") : ""}`;
      if (limitReached) {
        html += C.alert("warning", "Anda sudah mengubah password sebanyak 3 kali. Jika ingin mengubah password lebih dari 3 kali, silakan hubungi Admin IT untuk membuka batas atau mereset password Anda.", "Batas ubah password tercapai");
      } else {
        html += `<form id="password-form" class="space-y-4"><div class="grid gap-4 lg:grid-cols-3">${C.field({ label: "Password saat ini", htmlFor: "current-password", required: true, children: C.input({ id: "current-password", type: "password", value: currentPassword, autoComplete: "current-password", placeholder: "Masukkan password saat ini", required: true }) })}${C.field({ label: "Password baru", htmlFor: "new-password", required: true, hint: "Minimal 8 karakter.", children: C.input({ id: "new-password", type: "password", value: newPassword, autoComplete: "new-password", placeholder: "Masukkan password baru", required: true }) })}${C.field({ label: "Konfirmasi password baru", htmlFor: "confirm-password", required: true, children: C.input({ id: "confirm-password", type: "password", value: confirmPassword, autoComplete: "new-password", placeholder: "Ulangi password baru", required: true }) })}</div><div class="flex justify-end">${C.button({ type: "submit", icon: "lock", label: "Ubah password", loading: changingPassword, attrs: 'form="password-form"' })}</div></form>`;
      }
      html += `</section></div>`;
      paint(container, html);
    }

    container.addEventListener("click", (event) => {
      if (event.target.closest("[data-settings-refresh]")) void load(true);
      else if (event.target.closest("[data-settings-retry]")) void load(false);
      else if (event.target.closest("[data-settings-notice-dismiss]")) { notice = null; render(); }
    });
    container.addEventListener("input", (event) => {
      const t = event.target;
      if (!t.id) return;
      if (t.id === "setting-business-address" && draft) { dirty = true; draft.business_address = t.value; }
      else if (t.id === "setting-opening" && draft) { dirty = true; draft.opening_time = t.value; }
      else if (t.id === "setting-closing" && draft) { dirty = true; draft.closing_time = t.value; }
      else if (t.id === "current-password") currentPassword = t.value;
      else if (t.id === "new-password") newPassword = t.value;
      else if (t.id === "confirm-password") confirmPassword = t.value;
    });
    container.addEventListener("change", (event) => {
      const t = event.target;
      if (t.id === "setting-opening" && draft) { dirty = true; draft.opening_time = t.value; }
      else if (t.id === "setting-closing" && draft) { dirty = true; draft.closing_time = t.value; }
    });
    container.addEventListener("submit", async (event) => {
      if (event.target.id === "settings-form") {
        event.preventDefault();
        if (!draft) return;
        if (!/^\d{2}:\d{2}$/.test(draft.opening_time) || !/^\d{2}:\d{2}$/.test(draft.closing_time)) {
          saveError = "Jam buka dan jam tutup harus menggunakan format HH:MM.";
          render();
          return;
        }
        if (draft.opening_time >= draft.closing_time) {
          saveError = "Jam tutup harus setelah jam buka.";
          render();
          return;
        }
        saving = true;
        saveError = null;
        notice = null;
        render();
        const payload = {
          business_name: branch && branch.name ? R.formatBranchDisplayName(branch.name) : draft.business_name.trim(),
          business_address: draft.business_address.trim(),
          opening_time: draft.opening_time,
          closing_time: draft.closing_time,
        };
        try {
          const result = await R.api.updateSettings(payload);
          dirty = false;
          draft = settingsDraft(result);
          notice = { tone: "success", message: "Pengaturan cabang berhasil disimpan." };
          saving = false;
          render();
          await load(true);
        } catch (failure) {
          saving = false;
          saveError = R.errorMessage(failure);
          render();
        }
      } else if (event.target.id === "password-form") {
        event.preventDefault();
        if (passwordChangeCount >= maxPasswordChanges) return;
        if (!currentPassword) { passwordError = "Masukkan password saat ini."; render(); return; }
        if (newPassword.length < 8) { passwordError = "Password baru minimal 8 karakter."; render(); return; }
        if (newPassword !== confirmPassword) { passwordError = "Konfirmasi password baru tidak sama."; render(); return; }
        changingPassword = true;
        passwordError = null;
        passwordNotice = null;
        render();
        try {
          const updatedUser = await R.api.changePassword(currentPassword, newPassword);
          R.setStoredUser(updatedUser);
          ctx.session = updatedUser;
          const nextCount = updatedUser.password_change_count != null ? updatedUser.password_change_count : passwordChangeCount + 1;
          passwordChangeCount = nextCount;
          currentPassword = "";
          newPassword = "";
          confirmPassword = "";
          const sisa = Math.max(0, maxPasswordChanges - nextCount);
          passwordNotice = sisa > 0
            ? `Password berhasil diubah. Sisa kesempatan ubah password: ${sisa} dari ${maxPasswordChanges} kali.`
            : "Password berhasil diubah. Batas 3 kali ubah password kini telah tercapai.";
        } catch (failure) {
          passwordError = R.errorMessage(failure);
        } finally {
          changingPassword = false;
          render();
        }
      }
    });

    void load(false);
    return { destroy() { destroyed = true; reqId++; } };
  }

  (function bootstrap() {
    const ADMIN_NAVIGATION = [
      { href: "/admin", label: "Ringkasan", icon: "chart" },
      { href: "/admin/tiket", label: "Tiket", icon: "ticket" },
      { href: "/admin/pelanggan", label: "Pelanggan", icon: "users" },
      { href: "/admin/harga", label: "Harga Emas", icon: "goldBar" },
      { href: "/admin/staf", label: "Staf", icon: "users" },
    ];
    function isNavActive(pathname, href) {
      if (href === "/admin") return pathname === "/admin";
      if (href === "/admin/tiket" && pathname.startsWith("/admin/tickets")) return true;
      return pathname === href || pathname.startsWith(`${href}/`);
    }
    let rawPath = location.pathname || "/admin";
    if (rawPath.length > 1) rawPath = rawPath.replace(/\/+$/, "");
    const pathname = rawPath;

    const root = document.querySelector("[data-admin-root]");
    if (!root) return;
    const modalHost = document.createElement("div");
    modalHost.setAttribute("data-admin-modal-host", "");
    document.body.appendChild(modalHost);
    const modal = new C.ModalManager(modalHost);

    let session = null;
    let currentSection = null;
    let mobileOpen = false;
    let shellMounted = false;
    let contentEl = null;
    let mobileHeaderEl = null;

    const ctx = {
      session: null,
      modal,
      branchId: undefined,
      getSession() { return session; },
    };

    function logout() {
      if (currentSection) { try { currentSection.destroy(); } catch {} currentSection = null; }
      modal.close();
      R.clearAccessToken();
      session = null;
      ctx.session = null;
      window.location.replace("/");
    }

    function renderMobileHeader() {
      if (!mobileHeaderEl || !session) return;
      const current = ADMIN_NAVIGATION.find((item) => isNavActive(pathname, item.href)) || ADMIN_NAVIGATION[0];
      mobileHeaderEl.innerHTML = `<div class="flex items-center justify-between gap-3 px-4 py-3 sm:px-6"><div class="flex min-w-0 items-center gap-3">${C.brandMark("h-10 w-10 rounded-xl")}<div class="min-w-0"><p class="truncate text-sm font-black text-[#371f76]">Panel administrasi</p><p class="truncate text-[11px] font-bold text-[#525252]">${esc(current.label)}</p></div></div><div class="flex items-center gap-1">${C.button({ variant: "ghost", size: "icon", icon: "logout", className: "text-[#371f76]", attrs: 'data-admin-logout aria-label="Keluar dari akun"' })}${C.button({ variant: "outline", size: "icon", icon: mobileOpen ? "xmark" : "bars", attrs: `data-admin-mobile-toggle aria-label="${mobileOpen ? "Tutup navigasi" : "Buka navigasi"}" aria-expanded="${mobileOpen ? "true" : "false"}" aria-controls="admin-mobile-nav"` })}</div></div>${mobileOpen ? `<nav id="admin-mobile-nav" aria-label="Navigasi administrasi seluler" class="grid grid-cols-2 gap-2 border-t border-[#eceafe] bg-white/95 p-4 sm:grid-cols-4">${ADMIN_NAVIGATION.map((item) => { const active = isNavActive(pathname, item.href); return `<a href="${item.href}" aria-current="${active ? "page" : "false"}" class="flex items-center gap-2 rounded-xl border px-3 py-3 text-left text-xs font-extrabold ${active ? "border-brand bg-brand-soft text-brand-dark" : "border-line text-muted hover:bg-slate-50"}">${R.icon(item.icon)}${esc(item.label)}</a>`; }).join("")}</nav>` : ""}`;
      R.hydrateIcons(mobileHeaderEl);
    }

    function mountSection() {
      if (currentSection) { try { currentSection.destroy(); } catch {} currentSection = null; }
      contentEl.innerHTML = "";
      const map = {
        "/admin": mountDashboard,
        "/admin/tiket": mountTickets,
        "/admin/tickets": mountTickets,
        "/admin/pelanggan": mountCustomers,
        "/admin/harga": mountGoldPrices,
        "/admin/staf": mountStaff,
        "/admin/layanan": mountServices,
        "/admin/loket": mountCounters,
        "/admin/pengaturan": mountSettings,
      };
      const mount = map[pathname];
      if (mount) currentSection = mount(contentEl, ctx);
    }

    function renderShell() {
      const current = ADMIN_NAVIGATION.find((item) => isNavActive(pathname, item.href)) || ADMIN_NAVIGATION[0];
      const navHtml = ADMIN_NAVIGATION.map((item) => {
        const active = isNavActive(pathname, item.href);
        return `<a href="${item.href}"${active ? ' aria-current="page"' : ""} class="flex w-full items-center gap-3 rounded-xl px-4 py-3 text-left text-sm font-extrabold transition focus-visible:outline-none focus-visible:ring-4 focus-visible:ring-brand/30 ${active ? "bg-[#371f76] text-white shadow-[0_10px_22px_-12px_rgba(55,31,118,0.75)]" : "text-[#525252] hover:bg-[#f6f6ff] hover:text-[#371f76]"}">${R.icon(item.icon, `w-5 ${active ? "text-[#f5bd24]" : "text-[#737373]"}`)}${esc(item.label)}${active ? R.icon("chevronRight", "ml-auto text-white/70") : ""}</a>`;
      }).join("");
      const branchCard = session.branch ? `<div class="px-4 pt-5"><div class="rounded-2xl border border-[#ead48e]/70 bg-[#fbf7ec]/90 p-4"><p class="text-[10px] font-extrabold uppercase tracking-[0.16em] text-[#966e0e]">Cabang Anda</p><p class="mt-2 truncate text-sm font-extrabold text-[#371f76]">${esc(session.branch.name)}</p><p class="mt-1 text-[11px] font-semibold text-[#525252]">${esc(session.branch.code)} · Data terisolasi</p></div></div>` : "";
      root.innerHTML = `<div class="relative min-h-dvh overflow-x-hidden bg-[#f6f6ff] text-[#0f052c]">${C.kioskBackground()}<a href="#admin-content" class="skip-link">Lewati ke konten</a><aside class="fixed inset-y-0 left-0 z-50 hidden w-72 flex-col border-r border-[#eceafe] bg-white/80 text-[#0f052c] shadow-[0_12px_36px_-18px_rgba(55,31,118,0.18)] backdrop-blur-xl lg:flex"><div class="relative border-b border-[#eceafe] px-6 py-6"><div class="relative flex items-center gap-3">${C.brandMark("h-11 w-11 rounded-2xl shadow-sm")}<div><p class="text-xl font-black tracking-tight text-[#371f76]">Antrian REI</p><p class="text-[10px] font-extrabold uppercase tracking-[0.2em] text-[#966e0e]">Internal REI</p></div></div></div>${branchCard}<nav aria-label="Navigasi administrasi" class="flex-1 space-y-1 overflow-y-auto px-4 py-6">${navHtml}</nav><div class="border-t border-[#eceafe] p-4"><div class="flex items-center gap-3 rounded-2xl border border-[#eceafe] bg-[#f6f6ff]/80 p-3"><span class="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-[#371f76]/10 text-[#371f76]">${R.icon("userShield", "", "lg")}</span><div class="min-w-0 flex-1"><p class="truncate text-sm font-extrabold text-[#0f052c]">${esc(session.name)}</p><p class="truncate text-[11px] font-semibold text-[#525252]">${esc(R.formatAccountSubtitle(session.email))}</p></div>${C.button({ variant: "ghost", size: "icon", icon: "logout", className: "shrink-0 text-[#371f76] hover:bg-[#eceafe]/70", attrs: 'data-admin-logout aria-label="Keluar dari akun"' })}</div></div></aside><header class="sticky top-0 z-40 border-b border-[#eceafe] bg-white/80 backdrop-blur-xl lg:hidden" data-admin-mobile-header></header><div class="relative z-[1] flex min-h-dvh flex-col lg:pl-72"><main id="admin-content" class="mx-auto w-full max-w-[1600px] flex-1 px-4 py-6 sm:px-6 sm:py-8 lg:px-8"></main><footer class="border-t border-[#eceafe] bg-white/70 px-4 py-5 text-center text-xs font-bold text-muted backdrop-blur-md sm:px-6 lg:px-8">© 2026 Raja Emas Indonesia | Sistem Antrian</footer></div></div>`;
      R.hydrateIcons(root);
      contentEl = root.querySelector("#admin-content");
      mobileHeaderEl = root.querySelector("[data-admin-mobile-header]");
      shellMounted = true;
      renderMobileHeader();
      root.addEventListener("click", (event) => {
        if (event.target.closest("[data-admin-logout]")) { event.preventDefault(); logout(); return; }
        if (event.target.closest("[data-admin-mobile-toggle]")) { mobileOpen = !mobileOpen; renderMobileHeader(); return; }
        if (event.target.closest("#admin-mobile-nav a")) { mobileOpen = false; renderMobileHeader(); }
      });
      mountSection();
    }

    window.addEventListener("antrian:auth-expired", () => { logout(); });

    async function boot() {
      const token = R.getAccessToken();
      if (!token) { window.location.replace("/"); return; }
      try {
        const user = await R.api.me();
        if (!user.active) throw new Error("Akun Anda tidak aktif. Hubungi administrator.");
        if (user.role === "superadmin") { R.setStoredUser(user); window.location.replace("/superadmin"); return; }
        if (user.role !== "admin") { R.setStoredUser(user); window.location.replace("/loket"); return; }
        session = user;
        ctx.session = user;
        R.setStoredUser(user);
      } catch {
        R.clearAccessToken();
        session = null;
        ctx.session = null;
        window.location.replace("/");
        return;
      }
      if (!shellMounted) renderShell();
    }
    void boot();
  })();
})();
