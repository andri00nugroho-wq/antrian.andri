(function () {
  "use strict";
  const R = window.REI;
  const C = window.REICommon;
  const SA = window.REISuperadmin;
  const esc = R.escapeHtml;

  // ---------------- Overview ----------------
  function mountOverview(container, ctx) {
    let destroyed = false;
    const dash = { loading: true, refreshing: false, error: null, data: null };
    const branches = { loading: true, refreshing: false, error: null, data: null };
    let trafficBranch = null, trafficDetail = null, trafficLoading = false, trafficError = null;
    let dashReq = 0, branchReq = 0;

    async function loadDash(background) {
      const id = ++dashReq;
      if (background) dash.refreshing = true; else if (!dash.data) dash.loading = true;
      dash.error = null;
      render();
      try {
        const result = await R.api.superadminDashboard();
        if (id !== dashReq || destroyed) return;
        dash.data = result;
      } catch (failure) {
        if (id === dashReq && !destroyed) dash.error = failure;
      } finally {
        if (id === dashReq && !destroyed) { dash.loading = false; dash.refreshing = false; render(); }
      }
    }
    async function loadBranches(background) {
      const id = ++branchReq;
      if (background) branches.refreshing = true; else if (!branches.data) branches.loading = true;
      branches.error = null;
      render();
      try {
        const result = await R.api.superadminBranches(true);
        if (id !== branchReq || destroyed) return;
        branches.data = result;
      } catch (failure) {
        if (id === branchReq && !destroyed) branches.error = failure;
      } finally {
        if (id === branchReq && !destroyed) { branches.loading = false; branches.refreshing = false; render(); }
      }
    }
    function closeTraffic() {
      trafficBranch = null; trafficDetail = null; trafficLoading = false; trafficError = null;
      ctx.modal.close();
    }
    function renderTrafficModal() {
      if (destroyed || !trafficBranch) return;
      const title = `Detail Antrian — ${R.formatBranchDisplayName(trafficBranch.branch_name)}`;
      const description = `Kode cabang: ${trafficBranch.branch_code} · Kondisi antrian hari ini`;
      let body = "";
      if (trafficLoading) {
        body = C.loading("Memuat detail antrian cabang...");
      } else if (trafficError) {
        body = C.errorState(trafficError, "data-traffic-retry");
      } else if (trafficDetail) {
        const s = trafficDetail.summary;
        const statBox = (label, value, cls) => `<div class="rounded-xl border border-line bg-slate-50 p-3 text-center"><p class="text-[10px] font-extrabold uppercase tracking-wider text-muted">${label}</p><p class="mt-1 text-xl font-black ${cls}">${value}</p></div>`;
        const svcRows = (trafficDetail.services || []).map((svc) => `<tr><td class="${C.TABLE_CELL}"><span class="font-extrabold">${esc(svc.service_code)}</span> — ${esc(svc.service_name)}</td><td class="${C.TABLE_CELL}">${svc.waiting_count}</td><td class="${C.TABLE_CELL}">${svc.called_count}</td><td class="${C.TABLE_CELL}">${svc.serving_count}</td><td class="${C.TABLE_CELL}">${svc.completed_count}</td><td class="${C.TABLE_CELL}"><strong>${svc.total_today}</strong></td></tr>`).join("");
        const activeTickets = trafficDetail.active_tickets || [];
        const activeHtml = activeTickets.length
          ? `<div class="mt-2 max-h-64 overflow-y-auto rounded-xl border border-line"><table class="w-full text-sm"><thead class="bg-slate-50"><tr><th class="${C.TABLE_HEAD}">Nomor</th><th class="${C.TABLE_HEAD}">Status</th><th class="${C.TABLE_HEAD}">Pelanggan</th><th class="${C.TABLE_HEAD}">Layanan</th><th class="${C.TABLE_HEAD}">Counter</th><th class="${C.TABLE_HEAD}">Ambil</th></tr></thead><tbody class="divide-y divide-line">${activeTickets.map((t) => `<tr><td class="${C.TABLE_CELL}"><strong>${esc(t.ticket_code)}</strong></td><td class="${C.TABLE_CELL}">${R.ticketBadgeHtml(t.status)}</td><td class="${C.TABLE_CELL}">${esc(t.customer_name || "Umum")}</td><td class="${C.TABLE_CELL}">${esc(t.service_code)}</td><td class="${C.TABLE_CELL}">${esc(t.counter_name || "-")}</td><td class="${C.TABLE_CELL}">${esc(R.formatTime(t.queued_at))}</td></tr>`).join("")}</tbody></table></div>`
          : `<p class="mt-2 text-xs text-muted">Tidak ada tiket yang sedang menunggu atau dilayani saat ini.</p>`;
        body = `<div class="space-y-5"><div class="grid grid-cols-2 gap-3 sm:grid-cols-5">${statBox("Menunggu", s.waiting_count, "text-ink")}${statBox("Dipanggil", s.called_count, "text-amber-600")}${statBox("Dilayani", s.serving_count, "text-brand")}${statBox("Selesai", s.completed_count, "text-emerald-700")}${statBox("Rata Tunggu", s.avg_wait_minutes !== null && s.avg_wait_minutes !== undefined ? `${s.avg_wait_minutes}m` : "-", "text-ink")}</div><div class="flex flex-wrap gap-2">${C.buttonLink({ href: `/tv?branch=${encodeURIComponent(s.branch_code)}`, target: "_blank", variant: "outline", size: "sm", icon: "desktop", label: "Buka TV Cabang" })}${C.buttonLink({ href: `/kiosk?branch=${encodeURIComponent(s.branch_code)}`, target: "_blank", variant: "outline", size: "sm", icon: "qrcode", label: "Buka Kiosk Cabang" })}${C.buttonLink({ href: "/loket", target: "_blank", variant: "outline", size: "sm", icon: "users", label: "Buka Counter" })}${C.button({ type: "button", variant: "ghost", size: "sm", icon: "refresh", label: "Segarkan", attrs: "data-traffic-refresh" })}</div><div><h3 class="text-sm font-black text-ink">Rincian per Layanan</h3><div class="mt-2 overflow-x-auto rounded-xl border border-line"><table class="w-full text-sm"><thead class="bg-slate-50"><tr><th class="${C.TABLE_HEAD}">Layanan</th><th class="${C.TABLE_HEAD}">Menunggu</th><th class="${C.TABLE_HEAD}">Dipanggil</th><th class="${C.TABLE_HEAD}">Dilayani</th><th class="${C.TABLE_HEAD}">Selesai</th><th class="${C.TABLE_HEAD}">Total</th></tr></thead><tbody class="divide-y divide-line">${svcRows}</tbody></table></div></div><div><h3 class="text-sm font-black text-ink">Antrean Aktif Saat Ini (${activeTickets.length})</h3>${activeHtml}</div></div>`;
      }
      const sig = `traffic|${trafficBranch.branch_id}|${trafficLoading ? 1 : 0}|${trafficError ? 1 : 0}|${trafficDetail ? trafficDetail.summary.branch_code + JSON.stringify(trafficDetail.summary) + activeTicketsKey(trafficDetail) : ""}`;
      ctx.modal.render({
        title, description, body, size: "lg",
        onClose: closeTraffic,
      }, sig);
    }
    function activeTicketsKey(detail) {
      const list = detail.active_tickets || [];
      const services = detail.services || [];
      return `${list.length}:${services.map((s) => `${s.service_code}${s.waiting_count}${s.called_count}${s.serving_count}${s.completed_count}${s.total_today}`).join(",")}:${list.map((t) => `${t.ticket_code}${t.status}${t.counter_name || ""}`).join(",")}`;
    }
    async function openTrafficDetail(branch) {
      trafficBranch = branch; trafficDetail = null; trafficError = null; trafficLoading = true;
      renderTrafficModal();
      try {
        const detail = await R.api.superadminBranchTraffic(branch.branch_id);
        if (destroyed || !trafficBranch || trafficBranch.branch_id !== branch.branch_id) return;
        trafficDetail = detail;
      } catch (err) {
        if (destroyed || !trafficBranch) return;
        trafficError = err;
      } finally {
        if (!destroyed && trafficBranch && trafficBranch.branch_id === branch.branch_id) { trafficLoading = false; renderTrafficModal(); }
      }
    }

    function render() {
      if (destroyed) return;
      if (dash.loading && !dash.data) { SA.paint(container, C.loading("Memuat ringkasan pusat...")); return; }
      if (dash.error && !dash.data) { SA.paint(container, C.errorState(dash.error, "data-sa-dash-retry")); return; }
      const d = dash.data;
      let html = `<div class="space-y-6">${C.pageHeader({ eyebrow: "Pusat kendali", title: "Ringkasan jaringan cabang", description: "Pantau seluruh cabang Raja Emas Indonesia tanpa mencampur data operasional harian.", actions: `${SA.refreshButton(dash.refreshing || branches.refreshing)}${C.button({ icon: "plus", label: "Kelola cabang", attrs: "data-sa-nav-cabang" })}` })}`;
      if (d) {
        html += `<div class="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">${C.statCard({ icon: "building", label: "Total cabang", value: d.branches, detail: `${d.active_branches} cabang aktif`, tone: "navy" })}${C.statCard({ icon: "users", label: "Admin & staf", value: d.branch_admins + d.staff, detail: `${d.branch_admins} admin · ${d.staff} staf`, tone: "gold" })}${C.statCard({ icon: "ticket", label: "Tiket hari ini", value: d.tickets_today, detail: "Seluruh cabang", tone: "brand" })}${C.statCard({ icon: "server", label: "Antrean job", value: d.pending_jobs, detail: "Menunggu diproses", tone: "blue" })}</div>`;
      }
      // busiest branches
      let busiestInner = `<div class="flex flex-wrap items-center justify-between gap-4 border-b border-line px-5 py-4"><div><h2 class="font-black">Cabang paling ramai hari ini</h2><p class="mt-1 text-xs text-muted">Diurutkan berdasarkan jumlah antrean aktif (menunggu, dipanggil, dilayani) dan total tiket hari ini.</p></div>${R.badgeHtml("warning", `${R.icon("chart")}Live monitoring`)}</div>`;
      if (d && d.busiest_branches && d.busiest_branches.length) {
        busiestInner += `<div class="overflow-x-auto"><table class="w-full min-w-[880px]"><thead class="bg-slate-50"><tr><th class="${C.TABLE_HEAD}">Peringkat &amp; Cabang</th><th class="${C.TABLE_HEAD}">Antrean Aktif</th><th class="${C.TABLE_HEAD}">Menunggu</th><th class="${C.TABLE_HEAD}">Dipanggil / Dilayani</th><th class="${C.TABLE_HEAD}">Selesai</th><th class="${C.TABLE_HEAD}">Total Hari Ini</th><th class="${C.TABLE_HEAD}">Rata Tunggu</th><th class="${C.TABLE_HEAD}">Aksi &amp; Akses</th></tr></thead><tbody class="divide-y divide-line">${d.busiest_branches.map((item, idx) => `<tr class="hover:bg-slate-50/70"><td class="${C.TABLE_CELL}"><div class="flex items-center gap-3"><span class="flex h-8 w-8 shrink-0 items-center justify-center rounded-xl text-xs font-black ${idx === 0 && item.total_today > 0 ? "bg-amber-100 text-amber-800" : "bg-slate-100 text-muted"}">#${idx + 1}</span><div><p class="font-extrabold">${esc(R.formatBranchDisplayName(item.branch_name))}</p><p class="mt-0.5 text-[11px] font-bold text-muted">${esc(item.branch_code)}</p></div></div></td><td class="${C.TABLE_CELL}">${R.badgeHtml(item.active_queue_count > 0 ? "warning" : "neutral", `${item.active_queue_count} aktif`)}</td><td class="${C.TABLE_CELL}"><span class="font-black text-ink">${item.waiting_count}</span></td><td class="${C.TABLE_CELL}"><span class="font-bold text-brand">${item.called_count + item.serving_count}</span></td><td class="${C.TABLE_CELL}"><span class="font-bold text-emerald-700">${item.completed_count}</span></td><td class="${C.TABLE_CELL}"><span class="font-black text-ink">${item.total_today}</span></td><td class="${C.TABLE_CELL}"><span class="text-xs font-bold text-muted">${item.avg_wait_minutes !== null && item.avg_wait_minutes !== undefined ? `${item.avg_wait_minutes} mnt` : "-"}</span></td><td class="${C.TABLE_CELL}"><div class="flex flex-wrap gap-1.5">${C.button({ variant: "primary", size: "sm", icon: "search", label: "Detail", attrs: `data-traffic-open="${esc(item.branch_id)}"` })}${C.buttonLink({ href: `/tv?branch=${encodeURIComponent(item.branch_code)}`, target: "_blank", variant: "outline", size: "sm", icon: "desktop", label: "TV" })}${C.buttonLink({ href: `/kiosk?branch=${encodeURIComponent(item.branch_code)}`, target: "_blank", variant: "outline", size: "sm", icon: "qrcode", label: "Kiosk" })}${C.buttonLink({ href: "/loket", target: "_blank", variant: "ghost", size: "sm", icon: "users", label: "Counter" })}</div></td></tr>`).join("")}</tbody></table></div>`;
      } else {
        busiestInner += C.empty("building", "Belum ada data cabang", "Data kepadatan cabang hari ini akan muncul di sini.");
      }
      html += C.card(busiestInner, "overflow-hidden");
      // readiness
      let readyInner = `<div class="flex items-center justify-between gap-4 border-b border-line px-5 py-4"><div><h2 class="font-black">Kesiapan cabang</h2><p class="mt-1 text-xs text-muted">Status operasional, wilayah harga, serta akses TV, Kiosk, dan Counter.</p></div>${R.badgeHtml("success", `${R.icon("wifi")}Terhubung otomatis`)}</div>`;
      if (branches.loading) readyInner += C.loading("Memuat cabang...");
      else if (branches.error) readyInner += `<div class="p-5">${C.errorState(branches.error, "data-sa-branch-retry")}</div>`;
      else if (branches.data && branches.data.items && branches.data.items.length) {
        readyInner += `<div class="overflow-x-auto"><table class="w-full min-w-[680px]"><thead class="bg-slate-50"><tr><th class="${C.TABLE_HEAD}">Cabang</th><th class="${C.TABLE_HEAD}">Status</th><th class="${C.TABLE_HEAD}">Wilayah harga</th><th class="${C.TABLE_HEAD}">Akses Cabang</th></tr></thead><tbody class="divide-y divide-line">${branches.data.items.map((branch) => `<tr class="hover:bg-slate-50/70"><td class="${C.TABLE_CELL}"><p class="font-extrabold">${esc(R.formatBranchDisplayName(branch.name))}</p><p class="mt-0.5 text-[11px] font-bold text-muted">${esc(branch.code)}</p></td><td class="${C.TABLE_CELL}">${C.activeBadge(branch.active)}</td><td class="${C.TABLE_CELL}"><p class="text-xs font-bold">${esc(SA.regionLabel(branch.gold_karat_region, SA.GOLD_REGIONS))}</p><p class="mt-1 text-[11px] text-muted">Beli: ${esc(SA.regionLabel(branch.gold_buyback_region, SA.BUYBACK_REGIONS))}</p></td><td class="${C.TABLE_CELL}"><div class="flex flex-wrap gap-1.5">${C.buttonLink({ href: `/tv?branch=${encodeURIComponent(branch.code)}`, target: "_blank", variant: "outline", size: "sm", icon: "desktop", label: "TV" })}${C.buttonLink({ href: `/kiosk?branch=${encodeURIComponent(branch.code)}`, target: "_blank", variant: "outline", size: "sm", icon: "qrcode", label: "Kiosk" })}${C.buttonLink({ href: "/loket", target: "_blank", variant: "ghost", size: "sm", icon: "users", label: "Counter" })}</div></td></tr>`).join("")}</tbody></table></div>`;
      } else {
        readyInner += C.empty("building", "Belum ada cabang", "Tambahkan cabang pertama untuk mulai melayani pelanggan.");
      }
      html += C.card(readyInner, "overflow-hidden") + `</div>`;
      SA.paint(container, html);
    }

    container.addEventListener("click", (event) => {
      if (event.target.closest("[data-sa-refresh]")) { void loadDash(true); void loadBranches(true); return; }
      if (event.target.closest("[data-sa-nav-cabang]")) { window.location.href = "/superadmin/cabang"; return; }
      if (event.target.closest("[data-sa-dash-retry]")) { void loadDash(false); return; }
      if (event.target.closest("[data-sa-branch-retry]")) { void loadBranches(false); return; }
      const detailBtn = event.target.closest("[data-traffic-open]");
      if (detailBtn && dash.data) {
        const id = detailBtn.getAttribute("data-traffic-open");
        const item = (dash.data.busiest_branches || []).find((b) => String(b.branch_id) === String(id));
        if (item) void openTrafficDetail(item);
      }
    });
    const onModalClick = (event) => {
      if (event.target.closest("[data-traffic-refresh]") && trafficBranch) void openTrafficDetail(trafficBranch);
      if (event.target.closest("[data-traffic-retry]") && trafficBranch) void openTrafficDetail(trafficBranch);
    };
    ctx.modal.host.addEventListener("click", onModalClick);
    render();
    void loadDash(false);
    void loadBranches(false);
    return { destroy() { destroyed = true; dashReq++; branchReq++; ctx.modal.host.removeEventListener("click", onModalClick); } };
  }
  SA.register("ringkasan", mountOverview);

  // ---------------- Gold Prices ----------------
  function mountGold(container, ctx) {
    let destroyed = false;
    let branches = [];
    let branchCode = "";
    const resource = { loading: true, refreshing: false, error: null, data: null };
    let reqId = 0;
    let lm = null, lmLoading = true, lmRefreshing = false, lmError = null;

    async function loadBranches() {
      try {
        const result = await R.api.superadminBranches();
        if (destroyed) return;
        branches = (result && result.items) || [];
        render();
      } catch { /* branch filter optional; ignore */ }
    }
    async function load(background) {
      const id = ++reqId;
      if (background) resource.refreshing = true; else if (!resource.data) resource.loading = true;
      resource.error = null;
      render();
      try {
        const result = await R.api.prices(branchCode || undefined, !branchCode);
        if (id !== reqId || destroyed) return;
        resource.data = result;
      } catch (failure) {
        if (id === reqId && !destroyed) resource.error = failure;
      } finally {
        if (id === reqId && !destroyed) { resource.loading = false; resource.refreshing = false; render(); }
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
      let html = `<section class="${C.CARD_BASE} p-5 sm:p-6"><div class="mb-5 flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-[#ead48e] bg-gradient-to-r from-[#fbf7ec] via-[#f6efd9] to-[#fbf7ec] px-4 py-3.5"><div class="flex items-center gap-3"><span class="flex h-11 w-11 shrink-0 items-center justify-center rounded-xl border border-[#d4af37]/40 bg-white shadow-sm">${R.icon("goldBar", "h-6 w-6")}</span><div><p class="font-black text-[#272A30]">Harga LM Raja Emas Indonesia</p><p class="mt-0.5 text-xs font-semibold text-[#8A6914]">${lm && lm.updated_at ? `Diperbarui: ${esc(R.formatDateTime(lm.updated_at))}` : "Sinkronisasi otomatis dari Google Sheet REI"}</p></div></div><div class="flex items-center gap-2">${R.badgeHtml("gold", `${itemCount} pecahan`)}${C.button({ variant: "outline", size: "sm", icon: "refresh", label: "Segarkan", loading: lmRefreshing, attrs: "data-sa-lm-refresh" })}</div></div>`;
      if (lmError && !lm) html += C.alert("danger", `Gagal memuat harga LM Raja Emas Indonesia: ${esc(R.errorMessage(lmError))}`);
      else if (lmLoading) html += C.loading("Memuat harga LM Raja Emas Indonesia...");
      else if (lm && lm.items && lm.items.length) {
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
      const prices = resource.data;
      const branchOptions = [{ value: "", label: "Semua Wilayah (Umum)" }].concat(branches.map((b) => ({ value: b.code, label: `${R.formatBranchDisplayName(b.name)} (${b.code})` })));
      const actions = `<div class="flex flex-wrap items-center gap-2">${C.select({ value: branchCode, options: branchOptions, className: "min-w-52", attrs: 'aria-label="Filter wilayah cabang" data-sa-gold-branch' })}${C.button({ variant: "outline", icon: "refresh", loading: resource.refreshing, label: "Segarkan", attrs: "data-sa-refresh" })}</div>`;
      let html = `<div class="space-y-5">${C.pageHeader({ eyebrow: "Referensi nasional & cabang", title: "Harga Emas", description: "Pantau harga jual dan harga beli kembali dari API Harga REI.", actions })}`;
      if (resource.error && !prices) html += C.card(`<div class="p-6">${C.errorState(resource.error, "data-sa-gold-retry")}</div>`);
      else if (resource.loading) html += C.card(C.loading("Memuat harga emas..."));
      else if (prices) {
        const selBranch = branches.find((b) => b.code === branchCode);
        const title = branchCode ? `Harga Emas Cabang ${selBranch ? selBranch.name : branchCode}` : "Harga Emas Seluruh Wilayah";
        const inner = `<div class="p-5 sm:p-6">${resource.error ? C.alert("danger", `Data terakhir masih ditampilkan. ${esc(R.errorMessage(resource.error))}`, null, "mb-4") : ""}<div class="mb-5 flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-[#D5D7DC] bg-gradient-to-r from-[#ECEEF2] via-[#F5F6F8] to-[#E5E7EB] px-4 py-3.5"><div class="flex items-center gap-3"><span class="flex h-11 w-11 shrink-0 items-center justify-center rounded-xl border border-[#D4AF37]/40 bg-white shadow-sm">${R.icon("goldBar", "h-6 w-6")}</span><div><p class="font-black text-[#272A30]">${esc(title)}</p><p class="mt-0.5 text-xs font-semibold text-[#8A6914]">Sumber: ${esc(prices.sumber || "API Harga REI")}</p></div></div>${R.badgeHtml("gold", "Diperbarui otomatis")}</div>${C.goldPrices(prices, false)}</div>`;
        html += C.card(inner);
      } else html += C.card(C.empty("goldBar", "Harga belum tersedia", "Data harga emas belum dapat dimuat dari API REI."));
      html += renderLm() + `</div>`;
      SA.paint(container, html);
    }
    container.addEventListener("click", (event) => {
      if (event.target.closest("[data-sa-refresh]")) void load(true);
      else if (event.target.closest("[data-sa-gold-retry]")) void load(false);
      else if (event.target.closest("[data-sa-lm-refresh]")) void loadLm(true);
    });
    container.addEventListener("change", (event) => {
      if (event.target.matches("[data-sa-gold-branch]")) {
        branchCode = event.target.value;
        resource.data = null;
        resource.loading = true;
        void load(false);
      }
    });
    render();
    void loadBranches();
    void load(false);
    void loadLm(false);
    return { destroy() { destroyed = true; reqId++; } };
  }
  SA.register("harga", mountGold);

  // ---------------- Branches ----------------
  function mountBranches(container, ctx) {
    let destroyed = false;
    const resource = { loading: true, refreshing: false, error: null, data: null };
    let reqId = 0;
    let search = "";
    let notice = null;
    let formOpen = false;
    let editing = null;
    let draft = { code: "", name: "", gold_karat_region: "jawa", gold_buyback_region: "jawa", active: true };
    let source = "rei";
    const directory = { loading: false, error: null, items: [] };
    let selectedCode = "";
    let branchSearch = "";
    let createAdmin = false;
    let admin = { name: "", email: "", password: "", active: true };
    let saving = false;
    let formError = null;

    async function load(background) {
      const id = ++reqId;
      if (background) resource.refreshing = true; else if (!resource.data) resource.loading = true;
      resource.error = null;
      render();
      try {
        const result = await R.api.superadminBranches(true);
        if (id !== reqId || destroyed) return;
        resource.data = result;
      } catch (failure) {
        if (id === reqId && !destroyed) resource.error = failure;
      } finally {
        if (id === reqId && !destroyed) { resource.loading = false; resource.refreshing = false; render(); }
      }
    }
    function allBranches() { return (resource.data && resource.data.items) || []; }
    function selectedRemote() { return directory.items.find((item) => item.code === selectedCode) || null; }
    function closeForm() {
      formOpen = false; editing = null;
      ctx.modal.close();
    }
    async function loadDirectory() {
      directory.loading = true; directory.error = null;
      renderModal();
      try {
        const result = await R.api.superadminReiBranches();
        if (destroyed) return;
        directory.items = (result && result.items) || [];
      } catch (err) {
        if (destroyed) return;
        directory.error = err;
      } finally {
        if (!destroyed) { directory.loading = false; renderModal(); }
      }
    }
    function openCreate() {
      editing = null;
      draft = { code: "", name: "", gold_karat_region: "jawa", gold_buyback_region: "jawa", active: true };
      source = "rei"; directory.items = []; directory.error = null; directory.loading = false;
      selectedCode = ""; branchSearch = ""; createAdmin = false;
      admin = { name: "", email: "", password: "", active: true };
      saving = false; formError = null; formOpen = true;
      renderModal();
      void loadDirectory();
    }
    function openEdit(branch) {
      editing = branch;
      draft = {
        code: branch.code || "", name: branch.name || "",
        gold_karat_region: branch.gold_karat_region || "jawa",
        gold_buyback_region: branch.gold_buyback_region || "jawa",
        active: branch.active !== false,
      };
      source = "manual"; selectedCode = ""; branchSearch = ""; createAdmin = false;
      admin = { name: "", email: "", password: "", active: true };
      saving = false; formError = null; formOpen = true;
      renderModal();
    }
    function selectRemote(code) {
      selectedCode = code;
      const remote = directory.items.find((item) => item.code === code);
      if (!remote) { renderModal(); return; }
      const local = remote.local_branch_id ? allBranches().find((item) => String(item.id) === String(remote.local_branch_id)) || null : null;
      draft = {
        code: local ? local.code : remote.code,
        name: local ? local.name : remote.name,
        gold_karat_region: local ? (local.gold_karat_region || "jawa") : "jawa",
        gold_buyback_region: local ? (local.gold_buyback_region || "jawa") : "jawa",
        active: local ? local.active !== false : true,
      };
      if (remote.linked) createAdmin = true;
      renderModal();
    }

    function renderModal() {
      if (destroyed || !formOpen) return;
      const remote = selectedRemote();
      const remoteLocked = source === "rei" && Boolean(remote);
      const existingLinked = Boolean(remote && remote.linked);
      const isEdit = Boolean(editing);
      let body = `<form id="branch-form" class="space-y-5">${formError ? C.alert("danger", esc(formError)) : ""}`;
      if (!isEdit) {
        let dirBlock = "";
        if (source === "rei") {
          if (directory.loading) {
            dirBlock = `<p class="flex items-center gap-2 py-3 text-sm font-bold text-muted" role="status">${R.icon("spinner", "text-brand", "", true)}Memuat direktori cabang REI...</p>`;
          } else if (directory.error) {
            dirBlock = `<div class="space-y-3">${C.alert("danger", esc(R.errorMessage(directory.error)))}${C.button({ type: "button", size: "sm", variant: "outline", label: "Coba lagi", attrs: "data-directory-retry" })}</div>`;
          } else {
            const filteredRemote = directory.items.filter((item) => `${item.name} ${item.code}`.toLowerCase().includes(branchSearch.trim().toLowerCase()));
            const opts = [{ value: "", label: "Pilih cabang REI" }].concat(filteredRemote.map((item) => ({ value: item.code, label: `${item.name} (${item.code})${item.linked ? " · Sudah terdaftar" : ""}` })));
            dirBlock = `<div class="space-y-3">${C.input({ id: "branch-search", value: branchSearch, placeholder: "Cari cabang REI...", attrs: 'data-modal-keep-focus="branch-search" aria-label="Cari cabang REI"' })}${C.select({ id: "branch-remote-select", value: selectedCode, options: opts, attrs: 'aria-label="Pilih cabang REI"' })}</div>`;
          }
        }
        body += `<div class="space-y-3 rounded-2xl border border-line bg-slate-50/70 p-4"><div class="flex flex-wrap items-center justify-between gap-3"><div><p class="text-sm font-extrabold text-ink">Sumber cabang</p><p class="mt-0.5 text-xs text-muted">Kode cabang REI dicocokkan dengan data lokal.</p></div><div class="flex gap-2">${C.button({ type: "button", size: "sm", variant: source === "rei" ? "primary" : "outline", icon: "cloud", label: "Direktori REI", attrs: 'data-branch-source="rei"' })}${C.button({ type: "button", size: "sm", variant: source === "manual" ? "primary" : "outline", icon: "edit", label: "Input manual", attrs: 'data-branch-source="manual"' })}</div></div>${dirBlock}</div>`;
      }
      body += `<div class="grid gap-4 sm:grid-cols-2">${C.field({ label: "Kode cabang", htmlFor: "branch-code", required: true, children: C.input({ id: "branch-code", value: draft.code, maxLength: 24, required: true, disabled: isEdit || remoteLocked }) })}${C.field({ label: "Nama cabang", htmlFor: "branch-name", required: true, children: C.input({ id: "branch-name", value: draft.name, maxLength: 120, required: true, disabled: remoteLocked }) })}</div>`;
      body += `<div class="grid gap-4 sm:grid-cols-2">${C.field({ label: "Wilayah harga karat", htmlFor: "branch-karat", children: C.select({ id: "branch-karat", value: draft.gold_karat_region, options: SA.GOLD_REGIONS, disabled: existingLinked }) })}${C.field({ label: "Wilayah beli kembali", htmlFor: "branch-buyback", children: C.select({ id: "branch-buyback", value: draft.gold_buyback_region, options: SA.BUYBACK_REGIONS, disabled: existingLinked }) })}</div>`;
      body += C.checkbox({ id: "branch-active", checked: draft.active, disabled: existingLinked, label: "Cabang aktif", description: "Cabang nonaktif tidak muncul di halaman publik." });
      if (!isEdit) {
        let adminFields = "";
        if (createAdmin) {
          adminFields = `<div class="grid gap-4 sm:grid-cols-2">${C.field({ label: "Nama admin", htmlFor: "branch-admin-name", required: true, children: C.input({ id: "branch-admin-name", value: admin.name, required: true }) })}${C.field({ label: "Email admin", htmlFor: "branch-admin-email", required: true, children: C.input({ id: "branch-admin-email", type: "email", value: admin.email, required: true }) })}${C.field({ label: "Kata sandi admin", htmlFor: "branch-admin-password", required: true, className: "sm:col-span-2", children: C.input({ id: "branch-admin-password", type: "password", value: admin.password, minLength: 10, required: true }) })}</div>`;
        }
        body += `<div class="space-y-4 rounded-2xl border border-line p-4"><div class="flex items-start gap-3 rounded-xl border border-line bg-slate-50/70 p-4${existingLinked ? " opacity-70" : ""}"><input id="branch-create-admin" type="checkbox"${createAdmin ? " checked" : ""}${existingLinked ? " disabled" : ""} class="mt-0.5 h-4 w-4 shrink-0 rounded border-line text-brand focus:ring-brand"><div><label for="branch-create-admin" class="text-sm font-extrabold text-ink">Buat akun admin cabang sekaligus</label><p class="mt-0.5 text-xs leading-relaxed text-muted">Admin cabang dapat mengelola staf, counter, dan antrean cabang ini.</p></div></div>${adminFields}</div>`;
      }
      if (!isEdit) body += C.alert("info", "Cabang baru otomatis mendapat layanan standar dan data staf cabang (berstatus Nonaktif).");
      body += `</form>`;
      const submitLabel = isEdit ? "Simpan perubahan" : existingLinked ? "Simpan admin cabang" : createAdmin ? "Buat cabang & admin" : "Buat cabang";
      const footer = `${C.button({ variant: "outline", label: "Batal", disabled: saving, attrs: "data-modal-close" })}${C.button({ type: "submit", icon: "check", loading: saving, disabled: existingLinked && !createAdmin, label: submitLabel, attrs: 'form="branch-form"' })}`;
      ctx.modal.render({
        title: isEdit ? "Ubah cabang" : "Tambah cabang & admin",
        description: "Pilih cabang REI, tetapkan wilayah harga yang berlaku, lalu buat akses admin cabang.",
        size: "lg", body, footer,
        onClose: closeForm,
      }, "branch-form", true);
    }

    async function submitForm() {
      const remote = selectedRemote();
      if (!editing && source === "rei" && !remote) { formError = "Pilih cabang dari direktori REI atau gunakan input manual."; renderModal(); return; }
      if (!editing && !/^[A-Z0-9][A-Z0-9_-]+$/.test(draft.code.trim().toUpperCase())) { formError = "Kode cabang minimal 2 karakter, hanya huruf, angka, tanda hubung, atau garis bawah."; renderModal(); return; }
      if (!editing && remote && remote.linked && !createAdmin) { formError = "Cabang sudah terdaftar. Aktifkan pembuatan akun admin untuk cabang ini."; renderModal(); return; }
      if (!editing && createAdmin && (!admin.name.trim() || !admin.email.trim() || admin.password.length < 10)) { formError = "Lengkapi nama, email, dan kata sandi admin minimal 10 karakter."; renderModal(); return; }
      saving = true; formError = null; renderModal();
      try {
        const payload = { ...draft, code: draft.code.trim().toUpperCase(), name: draft.name.trim() };
        let message;
        if (editing) {
          await R.api.updateBranch(editing.id, { name: payload.name, gold_karat_region: draft.gold_karat_region, gold_buyback_region: draft.gold_buyback_region, active: draft.active });
          message = `Cabang ${draft.name.trim()} berhasil diperbarui.`;
        } else if (createAdmin) {
          const result = await R.api.onboardBranchAdmin({ branch: payload, admin: { ...admin, name: admin.name.trim(), email: admin.email.trim().toLowerCase() } });
          message = result.branch_created
            ? `Cabang ${result.branch.name} dan akun admin ${result.user.name} berhasil dibuat.`
            : `Akun admin ${result.user.name} berhasil ditambahkan ke cabang ${result.branch.name}.`;
        } else {
          await R.api.createBranch(payload);
          message = `Cabang ${draft.name.trim()} berhasil dibuat bersama empat layanan standar.`;
        }
        saving = false;
        closeForm();
        notice = { tone: "success", message };
        render();
        await load(true);
      } catch (failure) {
        formError = R.errorMessage(failure);
        saving = false;
        renderModal();
      }
    }

    function render() {
      if (destroyed) return;
      const items = allBranches();
      const q = search.toLowerCase().trim();
      const filtered = items.filter((branch) => `${branch.name} ${branch.code}`.toLowerCase().includes(q));
      let html = `<div>${C.pageHeader({ eyebrow: "Struktur operasional", title: "Cabang", description: "Pilih cabang dari direktori REI, tetapkan wilayah harga, dan buat akun admin tanpa mencampur data cabang.", actions: `${C.button({ variant: "outline", icon: "refresh", loading: resource.refreshing, label: "Segarkan", attrs: "data-sa-refresh" })}${C.button({ icon: "plus", label: "Tambah cabang", attrs: "data-branch-add" })}` })}${C.noticeAlert(notice, "data-sa-notice-dismiss")}${resource.error ? `<div class="mb-4">${C.errorState(resource.error, "data-branches-retry")}</div>` : ""}`;
      let inner = `<div class="flex flex-col gap-3 border-b border-line p-4 sm:flex-row sm:items-center sm:justify-between"><div class="relative w-full sm:max-w-sm">${C.input({ id: "branch-search-filter", value: search, placeholder: "Cari nama atau kode cabang", className: "!pl-11", attrs: 'aria-label="Cari cabang" data-sa-branch-search' })}<span class="pointer-events-none absolute left-3.5 top-1/2 -translate-y-1/2 text-muted">${R.icon("search")}</span></div><p class="text-xs font-bold text-muted">${filtered.length} cabang</p></div>`;
      if (resource.loading) inner += C.loading("Memuat daftar cabang...");
      else if (filtered.length) {
        inner += `<div class="overflow-x-auto"><table class="w-full min-w-[820px]"><thead class="bg-slate-50"><tr><th class="${C.TABLE_HEAD}">Cabang</th><th class="${C.TABLE_HEAD}">Status</th><th class="${C.TABLE_HEAD}">Harga karat</th><th class="${C.TABLE_HEAD}">Harga beli kembali</th><th class="${C.TABLE_HEAD}">Aksi</th></tr></thead><tbody class="divide-y divide-line">${filtered.map((branch) => `<tr class="hover:bg-slate-50/70"><td class="${C.TABLE_CELL}"><div class="flex items-center gap-3"><span class="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-brand-soft text-brand">${R.icon("building", "", "lg")}</span><div><p class="font-extrabold">${esc(R.formatBranchDisplayName(branch.name))}</p><p class="mt-0.5 text-[11px] font-bold text-muted">${esc(branch.code)}</p></div></div></td><td class="${C.TABLE_CELL}">${C.activeBadge(branch.active)}</td><td class="${C.TABLE_CELL}"><p class="text-xs font-bold">${esc(SA.regionLabel(branch.gold_karat_region, SA.GOLD_REGIONS))}</p></td><td class="${C.TABLE_CELL}"><p class="text-xs font-bold">${esc(SA.regionLabel(branch.gold_buyback_region, SA.BUYBACK_REGIONS))}</p></td><td class="${C.TABLE_CELL}"><div class="flex flex-wrap gap-2">${C.button({ variant: "outline", size: "sm", icon: "edit", label: "Ubah", attrs: `data-branch-edit="${esc(branch.id)}"` })}${C.buttonLink({ href: `/tv?branch=${encodeURIComponent(branch.code)}`, target: "_blank", variant: "ghost", size: "sm", icon: "desktop", label: "TV", ariaLabel: `Buka TV ${branch.name}` })}${C.buttonLink({ href: `/kiosk?branch=${encodeURIComponent(branch.code)}`, target: "_blank", variant: "ghost", size: "sm", icon: "qrcode", label: "Kiosk", ariaLabel: `Buka Kiosk ${branch.name}` })}${C.buttonLink({ href: "/loket", target: "_blank", variant: "ghost", size: "sm", icon: "users", label: "Counter", ariaLabel: `Buka Counter ${branch.name}` })}</div></td></tr>`).join("")}</tbody></table></div>`;
      } else {
        inner += C.empty("building", search ? "Cabang tidak ditemukan" : "Belum ada cabang", search ? "Coba kata kunci lain." : "Tambahkan cabang baru; empat layanan standar akan dibuat otomatis.", search ? "" : C.button({ icon: "plus", label: "Tambah cabang", attrs: "data-branch-add" }));
      }
      html += C.card(inner, "overflow-hidden") + `</div>`;
      SA.paint(container, html);
    }

    container.addEventListener("click", (event) => {
      if (event.target.closest("[data-sa-refresh]")) { void load(true); return; }
      if (event.target.closest("[data-branches-retry]")) { void load(false); return; }
      if (event.target.closest("[data-sa-notice-dismiss]")) { notice = null; render(); return; }
      if (event.target.closest("[data-branch-add]")) { openCreate(); return; }
      const editBtn = event.target.closest("[data-branch-edit]");
      if (editBtn) {
        const branch = allBranches().find((b) => String(b.id) === String(editBtn.getAttribute("data-branch-edit")));
        if (branch) openEdit(branch);
      }
    });
    container.addEventListener("input", (event) => {
      if (event.target.matches("[data-sa-branch-search]")) { search = event.target.value; render(); }
    });
    const onModalClick = (event) => {
      const srcBtn = event.target.closest("[data-branch-source]");
      if (srcBtn) {
        const next = srcBtn.getAttribute("data-branch-source");
        source = next;
        if (next === "manual") selectedCode = "";
        renderModal();
        return;
      }
      if (event.target.closest("[data-directory-retry]")) { void loadDirectory(); }
    };
    const onModalInput = (event) => {
      const t = event.target;
      if (!t || !t.id) return;
      if (t.id === "branch-code") { t.value = t.value.toUpperCase(); draft.code = t.value; }
      else if (t.id === "branch-name") draft.name = t.value;
      else if (t.id === "branch-admin-name") admin.name = t.value;
      else if (t.id === "branch-admin-email") admin.email = t.value;
      else if (t.id === "branch-admin-password") admin.password = t.value;
      else if (t.id === "branch-search") { branchSearch = t.value; renderModal(); }
    };
    const onModalChange = (event) => {
      const t = event.target;
      if (!t || !t.id) return;
      if (t.id === "branch-karat") { draft.gold_karat_region = t.value; renderModal(); }
      else if (t.id === "branch-buyback") { draft.gold_buyback_region = t.value; renderModal(); }
      else if (t.id === "branch-active") { draft.active = t.checked; renderModal(); }
      else if (t.id === "branch-create-admin") { createAdmin = t.checked; renderModal(); }
      else if (t.id === "branch-remote-select") selectRemote(t.value);
    };
    const onModalSubmit = (event) => {
      if (event.target && event.target.id === "branch-form") { event.preventDefault(); void submitForm(); }
    };
    ctx.modal.host.addEventListener("click", onModalClick);
    ctx.modal.host.addEventListener("input", onModalInput);
    ctx.modal.host.addEventListener("change", onModalChange);
    ctx.modal.host.addEventListener("submit", onModalSubmit);
    render();
    void load(false);
    return {
      destroy() {
        destroyed = true; reqId++;
        ctx.modal.host.removeEventListener("click", onModalClick);
        ctx.modal.host.removeEventListener("input", onModalInput);
        ctx.modal.host.removeEventListener("change", onModalChange);
        ctx.modal.host.removeEventListener("submit", onModalSubmit);
      },
    };
  }
  SA.register("cabang", mountBranches);

  // ---------------- Superadmin Counters (branch selector) ----------------
  function mountCounters(container, ctx) {
    let destroyed = false;
    const branchesRes = { loading: true, refreshing: false, error: null, data: null };
    let branchId = "";
    let subMount = null;
    let reqId = 0;
    function destroySub() {
      if (subMount && typeof subMount.destroy === "function") { try { subMount.destroy(); } catch {} }
      subMount = null;
    }
    async function load() {
      const id = ++reqId;
      branchesRes.loading = !branchesRes.data;
      branchesRes.error = null;
      render();
      try {
        const result = await R.api.superadminBranches(true);
        if (id !== reqId || destroyed) return;
        branchesRes.data = result;
      } catch (failure) {
        if (id === reqId && !destroyed) branchesRes.error = failure;
      } finally {
        if (id === reqId && !destroyed) { branchesRes.loading = false; render(); }
      }
    }
    function render() {
      if (destroyed) return;
      destroySub();
      if (branchesRes.loading && !branchesRes.data) {
        SA.paint(container, C.card(`<div class="p-6">${C.loading("Memuat daftar cabang...")}</div>`));
        return;
      }
      if (branchesRes.error && !branchesRes.data) {
        SA.paint(container, C.card(`<div class="p-6">${C.errorState(branchesRes.error, "data-sa-counters-retry")}</div>`));
        return;
      }
      const items = (branchesRes.data && branchesRes.data.items) || [];
      if (!branchId && items.length) branchId = String(items[0].id);
      const opts = items.map((b) => ({ value: String(b.id), label: `${R.formatBranchDisplayName(b.name)} (${b.code})` }));
      const html = `<div class="space-y-5">${C.card(`<div class="p-5"><div class="max-w-md">${C.field({ label: "Pilih cabang", htmlFor: "superadmin-counter-branch", children: C.select({ id: "superadmin-counter-branch", value: branchId, options: opts }) })}</div></div>`)}<div data-counters-mount=""></div></div>`;
      SA.paint(container, html);
      if (branchId && SA.registerCountersForBranch) {
        const mountEl = container.querySelector("[data-counters-mount]");
        if (mountEl) subMount = SA.registerCountersForBranch(mountEl, { session: ctx.session, modal: ctx.modal }, branchId);
      }
    }
    container.addEventListener("click", (event) => {
      if (event.target.closest("[data-sa-counters-retry]")) { branchId = ""; void load(); }
    });
    container.addEventListener("change", (event) => {
      if (event.target && event.target.id === "superadmin-counter-branch") { branchId = event.target.value; render(); }
    });
    void load();
    return { destroy() { destroyed = true; reqId++; destroySub(); } };
  }
  SA.register("counter", mountCounters);

  // ---------------- Superadmin Services ----------------
  function mountServices(container, ctx) {
    let destroyed = false;
    let branches = [];
    let branchesLoading = true;
    let branchesError = null;
    let branchId = "";
    let services = null;
    let servicesLoading = false;
    let servicesRefreshing = false;
    let servicesError = null;
    let servicesReq = 0;
    let notice = null;
    let formOpen = false;
    let editing = null;
    let draft = {};
    let saving = false;
    let formError = null;
    let deleting = null;
    let deleteLoading = false;

    async function loadBranches() {
      branchesLoading = true; branchesError = null;
      render();
      try {
        const result = await R.api.superadminBranches(true);
        if (destroyed) return;
        branches = (result && result.items) || [];
      } catch (err) {
        if (destroyed) return;
        branchesError = err;
      } finally {
        if (!destroyed) {
          branchesLoading = false;
          if (!branchId && branches.length) branchId = String(branches[0].id);
          render();
          if (branchId) void loadServices(false);
        }
      }
    }
    async function loadServices(background) {
      if (!branchId) return;
      const id = ++servicesReq;
      if (background && services) servicesRefreshing = true; else servicesLoading = true;
      servicesError = null;
      render();
      try {
        const result = await R.api.superadminBranchServices(branchId);
        if (id !== servicesReq || destroyed) return;
        services = result || [];
      } catch (err) {
        if (id === servicesReq && !destroyed) servicesError = err;
      } finally {
        if (id === servicesReq && !destroyed) { servicesLoading = false; servicesRefreshing = false; render(); }
      }
    }
    function closeForm() {
      if (saving) return;
      formOpen = false; editing = null; formError = null;
      ctx.modal.close();
    }
    function closeDelete() {
      if (deleteLoading) return;
      deleting = null;
      ctx.modal.close();
    }
    function openCreate() {
      editing = null;
      draft = { code: "", name: "", avgDuration: "10", sortOrder: "1", active: true, applyAll: false, selectedBranchIds: [String(branchId)] };
      saving = false; formError = null; formOpen = true;
      renderModal();
    }
    function openEdit(svc) {
      editing = svc;
      draft = { code: svc.code || "", name: svc.name || "", avgDuration: String(svc.avg_duration_minutes ?? 10), sortOrder: String(svc.sort_order ?? 1), active: svc.active !== false, applyAll: false, selectedBranchIds: [String(branchId)] };
      saving = false; formError = null; formOpen = true;
      renderModal();
    }
    function renderModal() {
      if (destroyed) return;
      if (deleting) {
        const svc = deleting;
        ctx.modal.render({
          title: "Hapus layanan?",
          description: `Layanan ${svc ? `${svc.code} · ${svc.name}` : ""} akan dihapus permanen jika belum memiliki tiket atau counter terkait.`,
          size: "sm",
          body: C.alert("warning", "Tindakan ini tidak dapat dibatalkan. Pastikan data yang dipilih sudah benar."),
          footer: `${C.button({ variant: "outline", label: "Batal", disabled: deleteLoading, attrs: "data-modal-close" })}${C.button({ variant: "danger", icon: "trash", label: "Ya, hapus", loading: deleteLoading, attrs: "data-svc-delete-confirm" })}`,
          onClose: closeDelete,
          onEscape: closeDelete,
        }, `svc-delete-${svc ? svc.id : ""}-${deleteLoading}`, true);
        return;
      }
      if (!formOpen) { if (ctx.modal.open) ctx.modal.close(); return; }
      const isEdit = Boolean(editing);
      const presets = [
        { code: "A", name: "JUAL", order: "1", duration: "10" },
        { code: "B", name: "CEK BARANG", order: "2", duration: "8" },
        { code: "C", name: "BELI", order: "3", duration: "12" },
        { code: "D", name: "TANYA HARGA", order: "4", duration: "6" },
      ];
      let body = `<form id="superadmin-service-form" class="space-y-4">${formError ? C.alert("danger", esc(formError)) : ""}`;
      if (!isEdit) {
        body += `<div class="space-y-2 rounded-xl border border-brand/15 bg-brand-soft/40 p-3.5"><p class="text-[11px] font-extrabold uppercase tracking-wider text-brand">Katalog standar pusat</p><div class="flex flex-wrap gap-1.5">${presets.map((p) => `<button type="button" data-svc-preset="${p.code}" class="rounded-lg border border-brand/20 bg-white px-2.5 py-1 text-xs font-extrabold text-brand hover:bg-brand-soft">${p.code} · ${esc(p.name)}</button>`).join("")}</div><p class="text-[11px] font-semibold text-muted">Gunakan kode &amp; nama yang seragam antar cabang agar laporan analitik pusat tetap konsisten.</p></div>`;
        let branchList = "";
        if (!draft.applyAll) {
          branchList = `<div class="mt-2 max-h-40 space-y-1.5 overflow-y-auto rounded-xl border border-line bg-white p-2.5">${branches.map((branch) => {
            const id = String(branch.id);
            const checked = draft.selectedBranchIds.includes(id);
            return `<label class="flex cursor-pointer items-center gap-2.5 rounded-lg px-2 py-1.5 text-sm hover:bg-slate-50"><input type="checkbox" data-svc-branch="${esc(id)}"${checked ? " checked" : ""} class="h-4 w-4 rounded border-line text-brand focus:ring-brand"><span class="font-bold text-ink">${esc(R.formatBranchDisplayName(branch.name))}</span><span class="ml-auto text-xs font-bold text-muted">${esc(branch.code)}</span></label>`;
          }).join("")}</div>`;
        } else {
          branchList = `<p class="text-xs font-semibold text-muted">Layanan akan ditambahkan ke seluruh cabang (${branches.length} cabang).</p>`;
        }
        body += `<div class="space-y-2.5 rounded-xl border border-line bg-slate-50/70 p-4"><p class="text-xs font-extrabold uppercase tracking-wider text-muted">Berlaku untuk cabang</p><div class="grid grid-cols-2 gap-2"><button type="button" data-svc-apply="all" class="rounded-xl border px-3 py-2 text-xs font-extrabold transition ${draft.applyAll ? "border-brand bg-brand text-white" : "border-line bg-white text-ink hover:bg-slate-50"}">Semua cabang (All)</button><button type="button" data-svc-apply="pick" class="rounded-xl border px-3 py-2 text-xs font-extrabold transition ${!draft.applyAll ? "border-brand bg-brand text-white" : "border-line bg-white text-ink hover:bg-slate-50"}">Pilih beberapa cabang</button></div>${branchList}</div>`;
      }
      body += `<div class="grid gap-4 sm:grid-cols-2">${C.field({ label: "Kode layanan", htmlFor: "sa-service-code", required: true, hint: "Maksimal 8 huruf/angka, contoh: A, E, VIP.", children: C.input({ id: "sa-service-code", value: draft.code, maxLength: 8, required: true }) })}${C.field({ label: "Urutan tampil", htmlFor: "sa-service-order", required: true, children: C.input({ id: "sa-service-order", type: "number", min: 0, max: 999, value: draft.sortOrder, required: true }) })}</div>`;
      body += C.field({ label: "Nama layanan", htmlFor: "sa-service-name", required: true, children: C.input({ id: "sa-service-name", value: draft.name, maxLength: 120, placeholder: "Contoh: JUAL, BELI, KONSULTASI", required: true }) });
      body += C.field({ label: "Estimasi durasi (menit)", htmlFor: "sa-service-duration", required: true, children: C.input({ id: "sa-service-duration", type: "number", min: 1, max: 240, value: draft.avgDuration, required: true }) });
      body += C.checkbox({ id: "sa-service-active", checked: draft.active, label: "Layanan aktif", description: "Layanan nonaktif tidak ditampilkan di kiosk maupun antrean baru." });
      body += `</form>`;
      const footer = `${C.button({ variant: "outline", label: "Batal", disabled: saving, attrs: "data-modal-close" })}${C.button({ type: "submit", loading: saving, label: isEdit ? "Simpan perubahan" : "Tambah layanan", attrs: 'form="superadmin-service-form"' })}`;
      ctx.modal.render({
        title: isEdit ? "Edit layanan" : "Tambah layanan",
        description: "Atur kode, nama, estimasi durasi, dan cabang tujuan layanan.",
        body, footer, onClose: closeForm,
      }, "service-form", true);
    }
    async function submitForm() {
      const cleanCode = draft.code.trim().toUpperCase();
      const cleanName = draft.name.trim();
      const duration = Number(draft.avgDuration);
      const order = Number(draft.sortOrder);
      if (!/^[A-Z0-9]{1,8}$/.test(cleanCode)) { formError = "Kode layanan harus 1-8 huruf/angka tanpa spasi."; renderModal(); return; }
      if (cleanName.length < 2) { formError = "Nama layanan minimal 2 karakter."; renderModal(); return; }
      if (!Number.isFinite(duration) || duration < 1 || duration > 240) { formError = "Estimasi durasi harus 1-240 menit."; renderModal(); return; }
      if (!editing && !draft.applyAll && draft.selectedBranchIds.length === 0) { formError = "Pilih minimal satu cabang atau pilih Semua cabang."; renderModal(); return; }
      saving = true; formError = null; renderModal();
      try {
        let message;
        if (editing) {
          await R.api.updateSuperadminService(editing.id, { code: cleanCode, name: cleanName, avg_duration_minutes: Math.round(duration), sort_order: Number.isFinite(order) ? Math.round(order) : 0, active: draft.active });
          message = `Layanan ${cleanCode} · ${cleanName} berhasil diperbarui.`;
        } else {
          const result = await R.api.createSuperadminServiceBatch({ code: cleanCode, name: cleanName, avg_duration_minutes: Math.round(duration), sort_order: Number.isFinite(order) ? Math.round(order) : 0, active: draft.active, apply_all: draft.applyAll, branch_ids: draft.applyAll ? [] : draft.selectedBranchIds });
          const skippedNote = result.skipped_branches && result.skipped_branches.length ? ` (dilewati di ${result.skipped_branches.join(", ")} karena kode sudah ada)` : "";
          message = `Layanan ${cleanCode} · ${cleanName} ditambahkan ke ${result.created.length} cabang${skippedNote}.`;
        }
        saving = false; formOpen = false; editing = null;
        ctx.modal.close();
        notice = { tone: "success", message };
        render();
        await loadServices(true);
      } catch (failure) {
        formError = R.errorMessage(failure); saving = false; renderModal();
      }
    }
    async function confirmDelete() {
      if (!deleting) return;
      deleteLoading = true; notice = null;
      renderModal();
      try {
        await R.api.deleteSuperadminService(deleting.id);
        notice = { tone: "success", message: `Layanan ${deleting.code} · ${deleting.name} berhasil dihapus.` };
        deleting = null; deleteLoading = false; ctx.modal.close();
        render();
        await loadServices(true);
      } catch (failure) {
        notice = { tone: "danger", message: R.errorMessage(failure) };
        deleting = null; deleteLoading = false; ctx.modal.close();
        render();
      }
    }

    function render() {
      if (destroyed) return;
      const opts = branches.map((b) => ({ value: String(b.id), label: `${b.name} (${b.code})` }));
      const actions = `<div class="flex flex-wrap items-center gap-2">${C.select({ value: branchId, options: opts, className: "w-56", attrs: 'aria-label="Pilih cabang layanan" data-sa-svc-branch' })}${SA.refreshButton(servicesRefreshing)}${C.button({ type: "button", icon: "plus", disabled: !branchId, label: "Tambah layanan", attrs: "data-svc-add" })}</div>`;
      let html = `<div>${C.pageHeader({ eyebrow: "Manajemen layanan", title: "Layanan Cabang", description: "Tambah, ubah, aktif/nonaktifkan, dan hapus layanan antrean untuk setiap cabang.", actions })}${C.noticeAlert(notice, "data-sa-notice-dismiss")}`;
      let inner = "";
      const list = services || [];
      if (branchesLoading || servicesLoading) inner = C.loading("Memuat daftar layanan...");
      else if (servicesError) inner = `<div class="p-6">${C.errorState(servicesError, "data-svc-retry")}</div>`;
      else if (list.length) {
        inner = `<div class="overflow-x-auto"><table class="w-full min-w-[780px] border-collapse"><caption class="sr-only">Daftar layanan cabang</caption><thead class="bg-slate-50"><tr>${["Kode", "Nama layanan", "Estimasi", "Urutan", "Status", "Aksi"].map((l) => `<th scope="col" class="px-4 py-3 text-left text-[10px] font-black uppercase tracking-wider text-muted">${l}</th>`).join("")}</tr></thead><tbody class="divide-y divide-line">${list.map((svc) => `<tr class="hover:bg-slate-50/70"><td class="px-4 py-3.5 text-sm font-black text-brand">${esc(svc.code)}</td><td class="px-4 py-3.5 text-sm font-bold text-ink">${esc(svc.name)}</td><td class="px-4 py-3.5 text-sm font-semibold text-muted">${svc.avg_duration_minutes} menit</td><td class="px-4 py-3.5 text-sm font-semibold text-muted">${svc.sort_order}</td><td class="px-4 py-3.5">${C.activeBadge(svc.active)}</td><td class="px-4 py-3.5"><div class="flex flex-wrap gap-2">${C.button({ type: "button", variant: "outline", size: "sm", icon: "edit", label: "Edit", attrs: `data-svc-edit="${esc(svc.id)}"` })}${C.button({ type: "button", variant: "danger", size: "sm", icon: "trash", label: "Hapus", attrs: `data-svc-delete="${esc(svc.id)}"` })}</div></td></tr>`).join("")}</tbody></table></div>`;
      } else {
        inner = C.empty("route", "Belum ada layanan", "Tambahkan layanan pertama untuk cabang ini.", C.button({ type: "button", icon: "plus", disabled: !branchId, label: "Tambah layanan", attrs: "data-svc-add" }));
      }
      html += C.card(inner, "overflow-hidden") + `</div>`;
      SA.paint(container, html);
    }

    container.addEventListener("click", (event) => {
      if (event.target.closest("[data-sa-refresh]")) { void loadServices(true); return; }
      if (event.target.closest("[data-sa-notice-dismiss]")) { notice = null; render(); return; }
      if (event.target.closest("[data-svc-retry]")) { void loadServices(false); return; }
      if (event.target.closest("[data-svc-add]")) { if (branchId) openCreate(); return; }
      const edit = event.target.closest("[data-svc-edit]");
      if (edit && services) { const svc = services.find((s) => String(s.id) === edit.getAttribute("data-svc-edit")); if (svc) openEdit(svc); return; }
      const del = event.target.closest("[data-svc-delete]");
      if (del && services) { const svc = services.find((s) => String(s.id) === del.getAttribute("data-svc-delete")); if (svc) { deleting = svc; renderModal(); } }
    });
    container.addEventListener("change", (event) => {
      if (event.target && event.target.getAttribute("data-sa-svc-branch") !== null) {
        branchId = event.target.value;
        services = null; servicesError = null; servicesLoading = true;
        notice = null;
        render();
        void loadServices(false);
      }
    });
    const presets = { A: { code: "A", name: "JUAL", order: "1", duration: "10" }, B: { code: "B", name: "CEK BARANG", order: "2", duration: "8" }, C: { code: "C", name: "BELI", order: "3", duration: "12" }, D: { code: "D", name: "TANYA HARGA", order: "4", duration: "6" } };
    const onModalClick = (event) => {
      const preset = event.target.closest("[data-svc-preset]");
      if (preset) {
        const p = presets[preset.getAttribute("data-svc-preset")];
        if (p) { draft.code = p.code; draft.name = p.name; draft.sortOrder = p.order; draft.avgDuration = p.duration; renderModal(); }
        return;
      }
      const apply = event.target.closest("[data-svc-apply]");
      if (apply) { draft.applyAll = apply.getAttribute("data-svc-apply") === "all"; renderModal(); return; }
      if (event.target.closest("[data-svc-delete-confirm]")) void confirmDelete();
    };
    const onModalInput = (event) => {
      const t = event.target;
      if (!t || !t.id) return;
      if (t.id === "sa-service-code") { t.value = t.value.toUpperCase(); draft.code = t.value; }
      else if (t.id === "sa-service-name") draft.name = t.value;
      else if (t.id === "sa-service-order") draft.sortOrder = t.value;
      else if (t.id === "sa-service-duration") draft.avgDuration = t.value;
    };
    const onModalChange = (event) => {
      const t = event.target;
      if (!t) return;
      if (t.id === "sa-service-active") { draft.active = t.checked; return; }
      const branchAttr = t.getAttribute && t.getAttribute("data-svc-branch");
      if (branchAttr !== null && branchAttr !== undefined) {
        const id = branchAttr;
        if (t.checked) { if (!draft.selectedBranchIds.includes(id)) draft.selectedBranchIds.push(id); }
        else draft.selectedBranchIds = draft.selectedBranchIds.filter((item) => item !== id);
      }
    };
    const onModalSubmit = (event) => {
      if (event.target && event.target.id === "superadmin-service-form") { event.preventDefault(); void submitForm(); }
    };
    ctx.modal.host.addEventListener("click", onModalClick);
    ctx.modal.host.addEventListener("input", onModalInput);
    ctx.modal.host.addEventListener("change", onModalChange);
    ctx.modal.host.addEventListener("submit", onModalSubmit);
    render();
    void loadBranches();
    return {
      destroy() {
        destroyed = true; servicesReq++;
        ctx.modal.host.removeEventListener("click", onModalClick);
        ctx.modal.host.removeEventListener("input", onModalInput);
        ctx.modal.host.removeEventListener("change", onModalChange);
        ctx.modal.host.removeEventListener("submit", onModalSubmit);
      },
    };
  }
  SA.register("layanan", mountServices);

  // ---------------- Superadmin Users ----------------
  function mountUsers(container, ctx) {
    let destroyed = false;
    let branches = [];
    let branchFilter = "all";
    let users = null;
    let usersLoading = true;
    let usersRefreshing = false;
    let usersError = null;
    let usersReq = 0;
    let notice = null;
    let formOpen = false;
    let editing = null;
    let draft = {};
    let saving = false;
    let formError = null;
    let deleting = null;
    let deleteLoading = false;
    let unblockingId = null;
    const currentUserId = ctx.session ? ctx.session.id : null;

    async function loadBranches() {
      try {
        const result = await R.api.superadminBranches();
        if (!destroyed) branches = (result && result.items) || [];
      } catch { /* branches optional for filter */ }
    }
    async function loadUsers(background) {
      const id = ++usersReq;
      if (background && users) usersRefreshing = true; else usersLoading = true;
      usersError = null;
      render();
      try {
        const result = await R.api.superadminUsers(branchFilter === "all" ? undefined : { branch_id: branchFilter });
        if (id !== usersReq || destroyed) return;
        users = result || [];
      } catch (err) {
        if (id === usersReq && !destroyed) usersError = err;
      } finally {
        if (id === usersReq && !destroyed) { usersLoading = false; usersRefreshing = false; render(); }
      }
    }
    function closeForm() {
      if (saving) return;
      formOpen = false; editing = null; formError = null;
      ctx.modal.close();
    }
    function closeDelete() {
      if (deleteLoading) return;
      deleting = null;
      ctx.modal.close();
    }
    function openCreate() {
      editing = null;
      draft = { name: "", email: "", password: "", role: "staff", branch_id: branches[0] ? String(branches[0].id) : null, counter_id: null, active: true };
      saving = false; formError = null; formOpen = true;
      renderModal();
    }
    function openEdit(user) {
      editing = user;
      draft = { name: user.name || "", email: user.email || "", password: "", role: user.role || "staff", branch_id: user.branch_id != null ? String(user.branch_id) : null, counter_id: user.counter_id != null ? String(user.counter_id) : null, active: user.active !== false };
      saving = false; formError = null; formOpen = true;
      renderModal();
    }
    function renderModal() {
      if (destroyed) return;
      if (deleting) {
        const target = deleting;
        ctx.modal.render({
          title: "Hapus pengguna",
          description: `Akun ${target.name} akan dihapus. Akun sendiri dan admin aktif terakhir tidak dapat dihapus.`,
          size: "sm",
          body: C.alert("warning", "Tindakan ini tidak dapat dibatalkan. Pastikan data yang dipilih sudah benar."),
          footer: `${C.button({ variant: "outline", label: "Batal", disabled: deleteLoading, attrs: "data-modal-close" })}${C.button({ variant: "danger", icon: "trash", label: "Hapus", loading: deleteLoading, attrs: "data-user-delete-confirm" })}`,
          onClose: closeDelete,
          onEscape: closeDelete,
        }, `user-delete-${target.id}-${deleteLoading}`, true);
        return;
      }
      if (!formOpen) { if (ctx.modal.open) ctx.modal.close(); return; }
      const user = editing;
      const isEdit = Boolean(user);
      const isSelf = Boolean(user && currentUserId != null && String(user.id) === String(currentUserId));
      let body = `<form id="user-form" class="space-y-4">`;
      if (formError) body += C.alert("danger", esc(formError));
      if (isSelf) body += C.alert("info", "Anda sedang mengubah akun sendiri. Sistem memastikan minimal satu SUPERADMIN aktif tetap tersedia.");
      body += C.field({ label: "Nama lengkap", htmlFor: "managed-user-name", required: true, children: C.input({ id: "managed-user-name", value: draft.name, maxLength: 120, placeholder: "Nama pengguna", required: true }) });
      body += C.field({ label: "Email", htmlFor: "managed-user-email", required: true, children: C.input({ id: "managed-user-email", type: "email", value: draft.email, placeholder: "nama@rajaemas.id", disabled: isEdit, autoComplete: "off", required: true }) });
      body += C.field({
        label: isEdit ? "Kata sandi baru" : "Kata sandi",
        htmlFor: "managed-user-password",
        required: !isEdit,
        hint: isEdit ? "Kosongkan jika tidak ingin mengganti kata sandi." : "Minimal 10 karakter.",
        children: C.input({ id: "managed-user-password", type: "password", value: draft.password, placeholder: isEdit ? "Biarkan kosong untuk mempertahankan" : "Minimal 10 karakter", autoComplete: "new-password", maxLength: 200, required: !isEdit }),
      });
      body += C.field({
        label: "Peran",
        htmlFor: "managed-user-role",
        required: true,
        children: C.select({
          id: "managed-user-role",
          value: draft.role,
          required: true,
          options: [
            { value: "superadmin", label: "SUPERADMIN" },
            { value: "admin", label: "Admin cabang" },
            { value: "staff", label: "Staff" },
          ],
        }),
      });
      if (draft.role !== "superadmin") {
        const branchOptions = [{ value: "", label: "Pilih cabang" }].concat(branches.map((b) => ({ value: String(b.id), label: `${R.formatBranchDisplayName(b.name)} (${b.code})` })));
        body += C.field({ label: "Cabang", htmlFor: "managed-user-branch", required: true, children: C.select({ id: "managed-user-branch", value: draft.branch_id != null ? String(draft.branch_id) : "", options: branchOptions, required: true }) });
      } else {
        body += C.alert("warning", "SUPERADMIN memiliki akses pusat dan tidak terikat cabang.");
      }
      if (draft.role === "staff") body += C.alert("info", "Penugasan counter dapat diatur oleh admin cabang setelah akun staff dibuat.");
      body += C.checkbox({ id: "managed-user-active", checked: draft.active, label: "Akun aktif", description: "Akun nonaktif tidak dapat masuk ke sistem." });
      body += `</form>`;
      const footer = `${C.button({ variant: "outline", label: "Batal", disabled: saving, attrs: "data-modal-close" })}${C.button({ type: "submit", icon: "check", loading: saving, label: isEdit ? "Simpan perubahan" : "Buat pengguna", attrs: 'form="user-form"' })}`;
      ctx.modal.render({
        title: isEdit ? "Ubah pengguna" : "Tambah pengguna",
        description: "Atur peran dan cabang dengan cermat. Admin tidak dapat berpindah cabang sendiri.",
        size: "lg",
        body, footer, onClose: closeForm,
      }, "user-form", true);
    }
    async function submitForm() {
      const name = String(draft.name || "").trim();
      const email = String(draft.email || "").trim().toLowerCase();
      const password = String(draft.password || "");
      const user = editing;
      if (!name) { formError = "Nama lengkap wajib diisi."; renderModal(); return; }
      if (!email) { formError = "Email wajib diisi."; renderModal(); return; }
      if ((!user && password.length < 10) || (password && password.length < 10)) { formError = "Kata sandi minimal 10 karakter."; renderModal(); return; }
      if (draft.role !== "superadmin" && !draft.branch_id) { formError = "Pilih cabang untuk admin atau staff."; renderModal(); return; }
      saving = true; formError = null; renderModal();
      try {
        let message;
        if (user) {
          const payload = {
            name,
            password: password || undefined,
            role: draft.role,
            branch_id: draft.role === "superadmin" ? null : draft.branch_id,
            counter_id: draft.role === "staff" && String(draft.branch_id) === String(user.branch_id) ? user.counter_id : null,
            active: draft.active,
          };
          await R.api.updateManagedUser(user.id, payload);
          message = `Akun ${name} berhasil diperbarui.`;
        } else {
          await R.api.createManagedUser({
            name,
            email,
            password,
            role: draft.role,
            branch_id: draft.role === "superadmin" ? null : draft.branch_id,
            counter_id: null,
            active: draft.active,
          });
          message = `Akun ${name} berhasil dibuat.`;
        }
        saving = false; formOpen = false; editing = null;
        ctx.modal.close();
        notice = { tone: "success", message };
        render();
        await loadUsers(true);
      } catch (failure) {
        formError = R.errorMessage(failure); saving = false; renderModal();
      }
    }
    async function confirmDelete() {
      if (!deleting) return;
      deleteLoading = true; notice = null;
      renderModal();
      try {
        const name = deleting.name;
        await R.api.deleteManagedUser(deleting.id);
        notice = { tone: "success", message: `Pengguna ${name} berhasil dihapus.` };
        deleting = null; deleteLoading = false; ctx.modal.close();
        render();
        await loadUsers(true);
      } catch (failure) {
        notice = { tone: "danger", message: R.errorMessage(failure) };
        deleting = null; deleteLoading = false; ctx.modal.close();
        render();
      }
    }
    async function unblock(user) {
      if (unblockingId != null) return;
      unblockingId = String(user.id); notice = null;
      render();
      try {
        await R.api.unblockManagedUserLogin(user.id);
        notice = { tone: "success", message: `Blokir login ${user.name} berhasil dibuka.` };
        render();
        await loadUsers(true);
      } catch (failure) {
        notice = { tone: "danger", message: R.errorMessage(failure) };
        render();
      } finally {
        unblockingId = null;
        if (!destroyed) render();
      }
    }

    function render() {
      if (destroyed) return;
      const actions = `${SA.refreshButton(usersRefreshing)}${C.button({ type: "button", icon: "plus", label: "Tambah pengguna", attrs: "data-user-add" })}`;
      const allUsers = users || [];
      const visibleUsers = allUsers.filter((user) => user.role === "superadmin" || String(user.email || "").toLowerCase().endsWith("@monitor-cs.local"));
      let html = `<div>${C.pageHeader({ eyebrow: "Akses pusat & cabang", title: "Pengguna", description: "Kelola akun SUPERADMIN dan akun cabang dari Monitoring CS.", actions })}${C.noticeAlert(notice, "data-sa-notice-dismiss")}`;
      let inner = `<div class="flex flex-col gap-4 border-b border-line px-4 py-4 sm:flex-row sm:items-end sm:justify-between sm:px-5"><div class="w-full sm:max-w-xs">${C.field({ label: "Filter cabang", htmlFor: "user-branch-filter", children: C.select({ id: "user-branch-filter", value: branchFilter, options: [{ value: "all", label: "Semua cabang & SUPERADMIN" }].concat(branches.map((b) => ({ value: String(b.id), label: R.formatBranchDisplayName(b.name) }))), attrs: "data-user-branch-filter" }) })}</div><p class="text-xs font-extrabold text-muted">${visibleUsers.length} pengguna</p></div>`;
      if (usersError) inner += `<div class="p-6">${C.errorState(usersError, "data-user-retry")}</div>`;
      else if (usersLoading) inner += C.loading("Memuat pengguna...");
      else if (visibleUsers.length) {
        inner += `<div class="overflow-x-auto"><table class="w-full min-w-[920px] border-collapse"><thead class="bg-[#faf9fc]"><tr>${["Pengguna", "Username", "Peran", "Cabang", "Status", "Aksi"].map((l) => `<th class="${C.TABLE_HEAD}">${l}</th>`).join("")}</tr></thead><tbody class="divide-y divide-line">`;
        for (const user of visibleUsers) {
          const icon = user.role === "superadmin" ? "userShield" : "user";
          const now = Date.now();
          const lockedUntil = user.login_locked_until ? Date.parse(user.login_locked_until) : 0;
          inner += `<tr class="hover:bg-slate-50/60"><td class="${C.TABLE_CELL}"><div class="flex items-center gap-3"><span class="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-slate-100 text-navy">${R.icon(icon, "", "lg")}</span><span class="font-extrabold text-ink">${esc(user.name)}</span></div></td><td class="${C.TABLE_CELL} text-xs font-bold text-brand">${esc(R.formatAccountSubtitle(user.email))}</td><td class="${C.TABLE_CELL}">${SA.roleBadge(user.role)}</td><td class="${C.TABLE_CELL}">${user.branch ? `<div><p class="font-bold text-ink">${esc(R.formatBranchDisplayName(user.branch.name))}</p><p class="text-[11px] font-bold text-muted">${esc(user.branch.code)}</p></div>` : `<span class="text-xs font-semibold text-muted">Akses seluruh cabang</span>`}</td><td class="${C.TABLE_CELL}"><div class="flex flex-col items-start gap-1">${C.activeBadge(user.active)}${user.login_blocked ? R.badgeHtml("danger", "Login diblokir") : ""}${lockedUntil && lockedUntil > now ? R.badgeHtml("warning", `Jeda hingga ${esc(R.formatDateTime(user.login_locked_until))}`) : ""}</div></td><td class="${C.TABLE_CELL}"><div class="flex flex-wrap gap-2">${user.login_blocked ? C.button({ type: "button", variant: "secondary", size: "sm", label: "Buka blokir", loading: unblockingId === String(user.id), attrs: `data-user-unblock="${esc(user.id)}"` }) : ""}${C.button({ type: "button", variant: "outline", size: "sm", icon: "edit", label: "Ubah", attrs: `data-user-edit="${esc(user.id)}"` })}${C.button({ type: "button", variant: "ghost", size: "sm", icon: "trash", label: "Hapus", className: "text-red-600 hover:bg-red-50", attrs: `data-user-delete="${esc(user.id)}"` })}</div></td></tr>`;
        }
        inner += `</tbody></table></div>`;
      } else {
        inner += C.empty("users", "Belum ada pengguna", "Tambahkan admin untuk cabang atau SUPERADMIN baru.", C.button({ type: "button", icon: "plus", label: "Tambah pengguna", attrs: "data-user-add" }));
      }
      html += C.card(inner, "overflow-hidden") + `</div>`;
      SA.paint(container, html);
    }

    container.addEventListener("click", (event) => {
      if (event.target.closest("[data-sa-refresh]")) { void loadUsers(true); return; }
      if (event.target.closest("[data-sa-notice-dismiss]")) { notice = null; render(); return; }
      if (event.target.closest("[data-user-retry]")) { void loadUsers(false); return; }
      if (event.target.closest("[data-user-add]")) { openCreate(); return; }
      const edit = event.target.closest("[data-user-edit]");
      if (edit && users) { const user = users.find((u) => String(u.id) === edit.getAttribute("data-user-edit")); if (user) openEdit(user); return; }
      const unblockBtn = event.target.closest("[data-user-unblock]");
      if (unblockBtn && users) { const user = users.find((u) => String(u.id) === unblockBtn.getAttribute("data-user-unblock")); if (user) void unblock(user); return; }
      const del = event.target.closest("[data-user-delete]");
      if (del && users) { const user = users.find((u) => String(u.id) === del.getAttribute("data-user-delete")); if (user) { deleting = user; renderModal(); } }
    });
    container.addEventListener("change", (event) => {
      const t = event.target;
      if (t && t.id === "user-branch-filter") {
        branchFilter = t.value;
        users = null; usersError = null; usersLoading = true;
        notice = null;
        render();
        void loadUsers(false);
      }
    });
    const onModalClick = (event) => {
      if (event.target.closest("[data-user-delete-confirm]")) void confirmDelete();
    };
    const onModalInput = (event) => {
      const t = event.target;
      if (!t || !t.id) return;
      if (t.id === "managed-user-name") draft.name = t.value;
      else if (t.id === "managed-user-email") draft.email = t.value;
      else if (t.id === "managed-user-password") draft.password = t.value;
    };
    const onModalChange = (event) => {
      const t = event.target;
      if (!t || !t.id) return;
      if (t.id === "managed-user-role") {
        draft.role = t.value;
        if (draft.role === "superadmin") { draft.branch_id = null; draft.counter_id = null; }
        renderModal();
      } else if (t.id === "managed-user-branch") {
        draft.branch_id = t.value || null;
      } else if (t.id === "managed-user-active") {
        draft.active = t.checked;
      }
    };
    const onModalSubmit = (event) => {
      if (event.target && event.target.id === "user-form") { event.preventDefault(); void submitForm(); }
    };
    ctx.modal.host.addEventListener("click", onModalClick);
    ctx.modal.host.addEventListener("input", onModalInput);
    ctx.modal.host.addEventListener("change", onModalChange);
    ctx.modal.host.addEventListener("submit", onModalSubmit);
    render();
    void loadBranches().then(() => { if (!destroyed) render(); });
    void loadUsers(false);
    return {
      destroy() {
        destroyed = true; usersReq++;
        ctx.modal.host.removeEventListener("click", onModalClick);
        ctx.modal.host.removeEventListener("input", onModalInput);
        ctx.modal.host.removeEventListener("change", onModalChange);
        ctx.modal.host.removeEventListener("submit", onModalSubmit);
      },
    };
  }
  SA.register("pengguna", mountUsers);
})();
