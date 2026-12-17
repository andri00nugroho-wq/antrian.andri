(function () {
  "use strict";
  const R = window.REI;
  const C = window.REICommon;
  const SA = window.REISuperadmin;
  const esc = R.escapeHtml;

  // ---------------- Superadmin Kiosk Customers ----------------
  function mountKioskCustomers(container, ctx) {
    let destroyed = false;
    let branches = [];
    let data = null;
    let loading = true;
    let refreshing = false;
    let error = null;
    let notice = null;
    let branchId = "";
    let outcome = "";
    let search = "";
    let offset = 0;
    let selectedKeys = [];
    let deleting = false;
    let detailItem = null;
    let confirmDelete = null;
    let req = 0;

    function rowKey(item) { return `${item.branch_id}::${item.phone ?? ""}::${item.customer_name ?? ""}`; }
    function items() { return (data && data.items) || []; }
    function total() { return (data && data.total) || 0; }

    async function loadAll(nextOffset, isRefresh) {
      const targetOffset = nextOffset === undefined ? offset : nextOffset;
      const id = ++req;
      if (isRefresh) refreshing = true; else loading = true;
      error = null;
      render();
      try {
        const [branchList, cust] = await Promise.all([
          branches.length ? Promise.resolve({ items: branches }) : R.api.superadminBranches(),
          R.api.superadminCustomers({
            branch_id: branchId || undefined,
            search: search.trim() || undefined,
            transaction_outcome: outcome || undefined,
            limit: SA.LIST_PAGE_SIZE,
            offset: targetOffset,
          }),
        ]);
        if (id !== req || destroyed) return;
        if (!branches.length) branches = (branchList && branchList.items) || [];
        data = cust;
        selectedKeys = [];
      } catch (failure) {
        if (id === req && !destroyed) error = R.errorMessage(failure);
      } finally {
        if (id === req && !destroyed) { loading = false; refreshing = false; render(); }
      }
    }
    function renderModal() {
      if (destroyed) return;
      if (confirmDelete) {
        const description = confirmDelete.mode === "all"
          ? "Semua tiket dari pelanggan yang sesuai filter saat ini akan dihapus permanen. Lanjutkan?"
          : confirmDelete.mode === "selected"
            ? `Hapus ${confirmDelete.keys.length} pelanggan terpilih beserta riwayat tiketnya?`
            : `Hapus riwayat tiket untuk ${confirmDelete.item.customer_name || confirmDelete.item.phone || "pelanggan ini"}?`;
        ctx.modal.render({
          title: "Hapus Data Pelanggan Kiosk",
          description,
          size: "sm",
          body: C.alert("warning", "Tindakan ini tidak dapat dibatalkan. Pastikan data yang dipilih sudah benar."),
          footer: `${C.button({ variant: "outline", label: "Batal", disabled: deleting, attrs: "data-modal-close" })}${C.button({ variant: "danger", icon: "trash", label: "Ya, Hapus", loading: deleting, attrs: "data-kiosk-delete-confirm" })}`,
          onClose: () => { confirmDelete = null; ctx.modal.close(); },
          onEscape: () => { if (!deleting) { confirmDelete = null; ctx.modal.close(); } },
        }, "kiosk-delete", true);
        return;
      }
      if (detailItem) {
        const item = detailItem;
        const field = (label, valueHtml) => `<div><p class="text-xs font-bold text-muted">${label}</p><p class="mt-0.5 ${valueHtml}</p></div>`;
        ctx.modal.render({
          title: "Detail Pelanggan",
          description: `${item.branch_name} (${item.branch_code})`,
          body: `<div class="space-y-4 text-sm"><div class="grid gap-3 rounded-xl border border-line bg-slate-50/70 p-4 sm:grid-cols-2">${field("Nama Pelanggan", `<span class="font-semibold text-ink">${esc(item.customer_name || "Pelanggan umum")}</span>`)}${field("No. WhatsApp / HP", `<span class="font-mono font-semibold text-ink">${esc(item.phone || "-")}</span>`)}${field("Tiket Terakhir", `<span class="font-mono font-semibold text-ink">${esc(item.last_ticket_code || "-")} \u00b7 ${esc(item.last_service_name || "-")}</span>`)}${field("Kunjungan Terakhir", `<span class="text-ink">${esc(R.formatDateTime(item.last_visit_at))}</span>`)}${field("Total Kunjungan", `<span class="text-ink">${esc(String(item.total_visits))} kunjungan (${esc(String(item.transacted_count))} transaksi)</span>`)}${field("Hasil XRF", `<span class="text-ink">${esc(item.last_xrf_result || "-")}</span>`)}</div></div>`,
          footer: `${C.button({ variant: "outline", label: "Tutup", attrs: "data-modal-close" })}`,
          onClose: () => { detailItem = null; ctx.modal.close(); },
        }, `kiosk-detail-${rowKey(item)}`, true);
        return;
      }
      if (ctx.modal.open) ctx.modal.close();
    }
    async function executeDelete() {
      if (!confirmDelete) return;
      deleting = true; notice = null;
      renderModal(); render();
      try {
        let res;
        if (confirmDelete.mode === "single") {
          const item = confirmDelete.item;
          res = await R.api.superadminBulkDeleteCustomers({ customers: [{ branch_id: item.branch_id, phone: item.phone, customer_name: item.customer_name }] });
        } else if (confirmDelete.mode === "selected") {
          const selectedNow = items().filter((item) => confirmDelete.keys.includes(rowKey(item))).map((item) => ({ branch_id: item.branch_id, phone: item.phone, customer_name: item.customer_name }));
          res = await R.api.superadminBulkDeleteCustomers({ customers: selectedNow });
        } else {
          res = await R.api.superadminBulkDeleteCustomers({ delete_all: true, branch_id: branchId || undefined, search: search.trim() || undefined, transaction_outcome: outcome || undefined });
        }
        confirmDelete = null; deleting = false;
        notice = { tone: "success", message: `Berhasil menghapus ${res.deleted_count} riwayat tiket pelanggan.` };
        ctx.modal.close();
        offset = 0;
        await loadAll(0, true);
        if (!destroyed) render();
      } catch (failure) {
        notice = { tone: "danger", message: R.errorMessage(failure) };
        confirmDelete = null;
        ctx.modal.close();
        render();
      } finally {
        deleting = false;
        if (!destroyed) { render(); renderModal(); }
      }
    }
    function toggleSelectAll() {
      const list = items();
      const selectedSet = new Set(selectedKeys);
      const allSelected = list.length > 0 && list.every((item) => selectedSet.has(rowKey(item)));
      selectedKeys = allSelected ? [] : list.map(rowKey);
      render();
    }
    function toggleSelect(key) {
      selectedKeys = selectedKeys.includes(key) ? selectedKeys.filter((k) => k !== key) : selectedKeys.concat([key]);
      render();
    }

    function render() {
      if (destroyed) return;
      const list = items();
      const totalCount = total();
      const selectedSet = new Set(selectedKeys);
      const allSelected = list.length > 0 && list.every((item) => selectedSet.has(rowKey(item)));
      const branchOpts = [{ value: "", label: "Semua cabang" }].concat(branches.map((b) => ({ value: String(b.id), label: b.name })));
      let html = `<div class="space-y-5"><div class="flex flex-wrap items-start justify-between gap-4"><div><h2 class="text-xl font-semibold tracking-tight text-ink">Pelanggan Kiosk</h2><p class="mt-1 text-sm text-muted">Data pelanggan yang pernah mengambil nomor antrian melalui Kiosk atau WhatsApp di seluruh cabang.</p></div><div class="flex flex-wrap gap-2">${C.button({ type: "button", variant: "danger", size: "sm", icon: "trash", disabled: selectedKeys.length === 0 || deleting, label: `Hapus terpilih (${selectedKeys.length})`, attrs: "data-kiosk-delete-selected" })}${C.button({ type: "button", variant: "outline", size: "sm", icon: "trash", disabled: !totalCount || deleting, className: "border-red-200 text-red-700 hover:bg-red-50", label: `Hapus semua (${totalCount})`, attrs: "data-kiosk-delete-all" })}${C.button({ type: "button", variant: "outline", size: "sm", icon: "refresh", loading: refreshing, label: "Segarkan", attrs: "data-kiosk-refresh" })}</div></div>`;
      if (notice) html += C.alert(notice.tone, esc(notice.message));
      html += C.card(`<div class="grid gap-3 md:grid-cols-[220px_220px_minmax(0,1fr)_auto] md:items-end">${C.field({ label: "Cabang", htmlFor: "kiosk-customer-branch", children: C.select({ id: "kiosk-customer-branch", value: branchId, options: branchOpts, attrs: "data-kiosk-filter" }) })}${C.field({ label: "Hasil transaksi", htmlFor: "kiosk-customer-outcome", children: C.select({ id: "kiosk-customer-outcome", value: outcome, options: [{ value: "", label: "Semua hasil" }, { value: "transacted", label: "Bertransaksi" }, { value: "no_transaction", label: "Tidak bertransaksi" }], attrs: "data-kiosk-filter" }) })}${C.field({ label: "Cari pelanggan", htmlFor: "kiosk-customer-search", children: C.input({ id: "kiosk-customer-search", value: search, placeholder: "Cari nama atau nomor HP/WA...", attrs: 'data-kiosk-search data-paint-focus="kiosk-search"' }) })}<div class="flex items-center justify-between gap-3 rounded-xl border border-line bg-surface-soft px-4 py-2.5 text-xs"><span class="font-medium text-muted">Total</span><span class="text-base font-bold text-ink">${totalCount}</span></div></div>`, "p-5");
      if (loading) {
        html += C.card(C.loading("Memuat data pelanggan kiosk..."));
      } else if (error) {
        html += C.card(C.errorState(error, "data-kiosk-retry"), "p-6");
      } else if (list.length === 0) {
        html += C.card(C.empty("users", "Belum ada pelanggan kiosk", "Pelanggan yang mengambil nomor antrian melalui Kiosk atau WhatsApp akan muncul di sini."), "p-6");
      } else {
        let inner = `<div class="overflow-x-auto"><table class="w-full min-w-[900px] border-collapse text-left"><thead><tr class="border-b border-line bg-slate-50/70"><th class="w-10 px-4 py-3 text-left"><input type="checkbox" aria-label="Pilih semua pelanggan di halaman ini"${allSelected ? " checked" : ""} data-kiosk-select-all="" class="h-4 w-4 rounded border-line text-brand focus:ring-brand"></th><th class="${C.TABLE_HEAD}">Pelanggan</th><th class="${C.TABLE_HEAD}">Cabang</th><th class="${C.TABLE_HEAD}">Kunjungan</th><th class="${C.TABLE_HEAD}">Transaksi</th><th class="${C.TABLE_HEAD}">Terakhir</th><th class="${C.TABLE_HEAD}">Hasil</th><th class="${C.TABLE_HEAD} text-right">Aksi</th></tr></thead><tbody class="divide-y divide-line bg-white">`;
        for (const item of list) {
          const key = rowKey(item);
          const isTransacted = item.last_transaction_outcome === "transacted";
          inner += `<tr class="hover:bg-slate-50/60"><td class="px-4 py-3"><input type="checkbox" aria-label="Pilih ${esc(item.customer_name || item.phone || "pelanggan")}"${selectedSet.has(key) ? " checked" : ""} data-kiosk-select="${esc(key)}" class="h-4 w-4 rounded border-line text-brand focus:ring-brand"></td><td class="${C.TABLE_CELL}"><p class="font-bold text-ink">${esc(item.customer_name || "-")}</p><p class="font-mono text-xs text-muted">${esc(item.phone || "-")}</p></td><td class="${C.TABLE_CELL}"><p class="font-semibold text-ink">${esc(item.branch_name)}</p><p class="text-xs text-muted">${esc(item.branch_code)}</p></td><td class="${C.TABLE_CELL}"><span class="font-semibold text-ink">${esc(String(item.total_visits))}x</span>${item.last_service_name ? `<p class="text-xs text-muted">${esc(item.last_service_name)}</p>` : ""}</td><td class="${C.TABLE_CELL}"><span class="text-xs font-semibold text-emerald-700">${esc(String(item.transacted_count))} transaksi</span>${item.no_transaction_count > 0 ? `<p class="text-xs text-muted">${esc(String(item.no_transaction_count))} tidak transaksi</p>` : ""}</td><td class="${C.TABLE_CELL}"><p class="text-xs text-ink">${item.last_visit_at ? esc(R.formatDateTime(item.last_visit_at)) : "-"}</p><p class="font-mono text-xs text-muted">${esc(item.last_ticket_code || "-")}</p></td><td class="${C.TABLE_CELL}">${R.badgeHtml(isTransacted ? "success" : "neutral", isTransacted ? "Transaksi" : "Belum/Batal")}</td><td class="${C.TABLE_CELL} text-right"><div class="inline-flex items-center justify-end gap-2">${C.button({ type: "button", variant: "outline", size: "sm", label: "Detail", attrs: `data-kiosk-detail="${esc(key)}"` })}${C.button({ type: "button", variant: "outline", size: "sm", icon: "trash", disabled: deleting, label: "Hapus", attrs: `data-kiosk-delete="${esc(key)}"` })}</div></td></tr>`;
        }
        inner += `</tbody></table></div>`;
        inner += SA.listPagination({ offset, total: totalCount, limit: SA.LIST_PAGE_SIZE, loading: refreshing, label: "Paginasi pelanggan kiosk", noun: "pelanggan" });
        html += C.card(inner, "overflow-hidden");
      }
      html += `</div>`;
      SA.paint(container, html);
    }

    container.addEventListener("click", (event) => {
      if (event.target.closest("[data-kiosk-refresh]")) { void loadAll(offset, true); return; }
      if (event.target.closest("[data-kiosk-retry]")) { void loadAll(offset, false); return; }
      const delSelected = event.target.closest("[data-kiosk-delete-selected]");
      if (delSelected && !delSelected.disabled) { confirmDelete = { mode: "selected", keys: selectedKeys.slice() }; renderModal(); return; }
      const delAll = event.target.closest("[data-kiosk-delete-all]");
      if (delAll && !delAll.disabled) { confirmDelete = { mode: "all" }; renderModal(); return; }
      const detailBtn = event.target.closest("[data-kiosk-detail]");
      if (detailBtn) {
        const key = detailBtn.getAttribute("data-kiosk-detail");
        const item = items().find((row) => rowKey(row) === key);
        if (item) { detailItem = item; renderModal(); }
        return;
      }
      const delBtn = event.target.closest("[data-kiosk-delete]");
      if (delBtn) {
        const key = delBtn.getAttribute("data-kiosk-delete");
        const item = items().find((row) => rowKey(row) === key);
        if (item) { confirmDelete = { mode: "single", item }; renderModal(); }
        return;
      }
      const prev = event.target.closest("[data-sa-page-prev]");
      if (prev && !prev.disabled) { offset = Math.max(0, offset - SA.LIST_PAGE_SIZE); void loadAll(offset, false); return; }
      const next = event.target.closest("[data-sa-page-next]");
      if (next && !next.disabled) { offset = offset + SA.LIST_PAGE_SIZE; void loadAll(offset, false); return; }
    });
    container.addEventListener("input", (event) => {
      const t = event.target;
      if (t && t.id === "kiosk-customer-search") { search = t.value; offset = 0; void loadAll(0, false); }
    });
    container.addEventListener("change", (event) => {
      const t = event.target;
      if (!t) return;
      if (t.id === "kiosk-customer-branch") { branchId = t.value; offset = 0; void loadAll(0, false); return; }
      if (t.id === "kiosk-customer-outcome") { outcome = t.value; offset = 0; void loadAll(0, false); return; }
      if (t.hasAttribute && t.hasAttribute("data-kiosk-select-all")) { toggleSelectAll(); return; }
      if (t.hasAttribute && t.hasAttribute("data-kiosk-select")) { toggleSelect(t.getAttribute("data-kiosk-select")); }
    });
    const onModalClick = (event) => {
      if (event.target.closest("[data-kiosk-delete-confirm]")) void executeDelete();
    };
    ctx.modal.host.addEventListener("click", onModalClick);
    render();
    void loadAll(0, false);
    return {
      destroy() {
        destroyed = true; req++;
        ctx.modal.host.removeEventListener("click", onModalClick);
      },
    };
  }
  SA.register("pelanggan", mountKioskCustomers);

  // ---------------- Superadmin CRM Customers ----------------
  function mountCrmCustomers(container, ctx) {
    let destroyed = false;
    let data = null;
    let loading = true;
    let error = null;
    let search = "";
    let reviewedFilter = "all";
    let page = 0;
    let req = 0;

    async function loadData() {
      const id = ++req;
      loading = true; error = null;
      render();
      try {
        const reviewed = reviewedFilter === "yes" ? true : reviewedFilter === "no" ? false : undefined;
        const result = await R.api.superadminCrmCustomers({
          search: search.trim() || undefined,
          reviewed,
          limit: SA.LIST_PAGE_SIZE,
          offset: page * SA.LIST_PAGE_SIZE,
        });
        if (id !== req || destroyed) return;
        data = result;
      } catch (failure) {
        if (id === req && !destroyed) error = R.errorMessage(failure);
      } finally {
        if (id === req && !destroyed) { loading = false; render(); }
      }
    }
    function render() {
      if (destroyed) return;
      const syncStatus = data && data.sync_status;
      const totalCount = (data && data.total) || 0;
      const totalPages = data ? Math.max(1, Math.ceil(totalCount / SA.LIST_PAGE_SIZE)) : 1;
      const items = (data && data.items) || [];
      let html = `<div class="space-y-5"><div class="flex flex-wrap items-start justify-between gap-4"><div><h2 class="text-xl font-semibold tracking-tight text-ink">Customer CRM</h2><p class="mt-1 text-sm text-muted">Data customer resmi dari RajaEmas CRM yang tersimpan otomatis di PostgreSQL dan dipakai untuk deteksi pelanggan di Kiosk.</p></div>`;
      if (syncStatus) {
        const auto = syncStatus.enabled && syncStatus.configured;
        html += `<div class="flex flex-wrap items-center gap-2">${R.badgeHtml(auto ? "success" : "warning", auto ? `Auto-sync aktif \u00b7 tiap ${Math.round(syncStatus.interval_seconds / 60)} menit` : "Auto-sync nonaktif (.env CRM belum aktif)")}${syncStatus.last_synced_at ? `<span class="rounded-full border border-line bg-white px-3 py-1 text-xs font-medium text-muted">Terakhir sync: ${esc(R.formatDateTime(syncStatus.last_synced_at))}</span>` : ""}</div>`;
      }
      html += `</div>`;
      if (syncStatus && syncStatus.last_error) html += C.alert("warning", esc(syncStatus.last_error), "Catatan Sinkronisasi Otomatis");
      html += C.card(`<div class="grid gap-3 md:grid-cols-[minmax(0,1fr)_220px_auto] md:items-end">${C.field({ label: "Cari customer", htmlFor: "crm-customer-search", children: C.input({ id: "crm-customer-search", value: search, placeholder: "Cari nama, nomor HP, atau email...", attrs: 'data-crm-search data-paint-focus="crm-search"' }) })}${C.field({ label: "Review Google Maps", htmlFor: "crm-customer-reviewed", children: C.select({ id: "crm-customer-reviewed", value: reviewedFilter, options: [{ value: "all", label: "Semua status" }, { value: "yes", label: "Sudah review" }, { value: "no", label: "Belum review" }], attrs: "data-crm-reviewed" }) })}<div class="flex items-center justify-between gap-3 rounded-xl border border-line bg-surface-soft px-4 py-2.5 text-xs"><span class="font-medium text-muted">Tersimpan di DB</span><span class="text-base font-bold text-ink">${totalCount}</span></div></div>`, "p-5");
      if (loading) {
        html += C.card(C.loading("Memuat data customer CRM..."));
      } else if (error) {
        html += C.card(C.errorState(error, "data-crm-retry"), "p-6");
      } else if (!data || items.length === 0) {
        html += C.card(C.empty("users", "Belum ada data customer CRM", "Data customer akan masuk secara otomatis setelah CRM API diaktifkan di konfigurasi server."), "p-6");
      } else {
        let inner = `<div class="overflow-x-auto"><table class="w-full min-w-[780px] border-collapse text-left text-sm"><thead><tr class="border-b border-line bg-surface-soft text-xs font-semibold text-muted"><th class="px-4 py-3">ID CRM</th><th class="px-4 py-3">Nama</th><th class="px-4 py-3">No. HP</th><th class="px-4 py-3">Email</th><th class="px-4 py-3">Gender</th><th class="px-4 py-3">Google Maps</th><th class="px-4 py-3">Terdaftar CRM</th></tr></thead><tbody class="divide-y divide-line bg-white">`;
        for (const item of items) {
          inner += `<tr class="hover:bg-surface-soft/50"><td class="px-4 py-3 font-mono text-xs text-muted">#${esc(String(item.crm_id))}</td><td class="px-4 py-3 font-medium text-ink">${esc(item.name)}</td><td class="px-4 py-3 font-mono text-xs text-ink">${esc(item.phone || "-")}</td><td class="px-4 py-3 text-xs text-muted">${esc(item.email || "-")}</td><td class="px-4 py-3 text-xs text-muted">${esc(item.gender || "-")}</td><td class="px-4 py-3">${R.badgeHtml(item.is_google_maps_reviewed ? "success" : "neutral", item.is_google_maps_reviewed ? "Sudah review" : "Belum")}</td><td class="px-4 py-3 text-xs text-muted">${item.crm_created_at ? esc(R.formatDateTime(item.crm_created_at)) : "-"}</td></tr>`;
        }
        inner += `</tbody></table></div>`;
        inner += `<div class="flex flex-wrap items-center justify-between gap-3 border-t border-line bg-white px-4 py-3 text-xs text-muted"><span>Halaman ${page + 1} dari ${totalPages} \u00b7 Total ${totalCount} customer${syncStatus && syncStatus.total_remote != null ? ` (CRM: ${syncStatus.total_remote})` : ""}</span><div class="flex items-center gap-2">${C.button({ type: "button", variant: "outline", size: "sm", disabled: page === 0, label: "Sebelumnya", attrs: "data-crm-prev" })}${C.button({ type: "button", variant: "outline", size: "sm", disabled: page + 1 >= totalPages, label: "Berikutnya", attrs: "data-crm-next" })}</div></div>`;
        html += C.card(inner, "overflow-hidden");
      }
      html += `</div>`;
      SA.paint(container, html);
    }

    container.addEventListener("click", (event) => {
      if (event.target.closest("[data-crm-retry]")) { void loadData(); return; }
      const prev = event.target.closest("[data-crm-prev]");
      if (prev && !prev.disabled) { page = Math.max(0, page - 1); void loadData(); return; }
      const next = event.target.closest("[data-crm-next]");
      if (next && !next.disabled) { page = page + 1; void loadData(); }
    });
    container.addEventListener("input", (event) => {
      const t = event.target;
      if (t && t.id === "crm-customer-search") { search = t.value; page = 0; void loadData(); }
    });
    container.addEventListener("change", (event) => {
      const t = event.target;
      if (t && t.id === "crm-customer-reviewed") { reviewedFilter = t.value; page = 0; void loadData(); }
    });
    render();
    void loadData();
    return { destroy() { destroyed = true; req++; } };
  }
  SA.register("crm_customers", mountCrmCustomers);

  // ---------------- Superadmin Customer API ----------------
  function mountCustomerApi(container, ctx) {
    let destroyed = false;
    let config = null;
    let customers = null;
    let branches = [];
    let loading = true;
    let saving = false;
    let loadingCustomers = false;
    let notice = null;
    let error = null;
    let enabled = false;
    let label = "Integrasi Eksternal";
    let notes = "";
    let rateLimitRpm = "60";
    let dailyQuota = "5000";
    let maxLimitRows = "100";
    let maxResponseKb = "512";
    let allowedIps = "";
    let manualKey = "";
    let revealedKey = null;
    let copiedText = null;
    let copyTimer = null;
    let dataTab = "customers";
    let branchId = "";
    let search = "";
    let outcome = "";
    let offset = 0;
    let selectedCustomerKeys = [];
    let deleteCustomerConfirm = null;
    let deletingCustomers = false;
    let staffList = null;
    let loadingStaff = false;
    let staffBranchFilter = "";
    let staffSearch = "";
    let staffOffset = 0;
    let syncBranchId = "";
    let syncingStaff = false;
    let syncingDirectory = false;
    let req = 0;

    function customerRowKey(item) { return `${item.branch_id}::${item.phone ?? ""}::${item.customer_name ?? ""}`; }
    function customerItems() { return (customers && customers.items) || []; }
    function customerTotal() { return (customers && customers.total) || 0; }

    async function loadAll() {
      const id = ++req;
      loading = true; error = null;
      render();
      try {
        const [cfg, branchList, cust] = await Promise.all([
          R.api.superadminCustomerApiConfig(),
          R.api.superadminBranches(),
          R.api.superadminCustomers({ limit: SA.LIST_PAGE_SIZE, offset: 0 }),
        ]);
        if (id !== req || destroyed) return;
        config = cfg;
        enabled = String(cfg.enabled) === "true" || cfg.enabled === true;
        label = cfg.api_key_label || "";
        notes = cfg.notes || "";
        rateLimitRpm = String(cfg.rate_limit_per_minute ?? 60);
        dailyQuota = String(cfg.daily_quota ?? 5000);
        maxLimitRows = String(cfg.max_limit_per_request ?? 100);
        maxResponseKb = String(cfg.max_response_kb ?? 512);
        allowedIps = cfg.allowed_ips ?? "";
        branches = (branchList && branchList.items) || [];
        if (branches.length && !syncBranchId) syncBranchId = String(branches[0].id);
        customers = cust || { items: [], total: 0 };
        selectedCustomerKeys = [];
      } catch (loadError) {
        if (id === req && !destroyed) error = loadError;
      } finally {
        if (id === req && !destroyed) { loading = false; render(); }
      }
    }
    async function loadCustomers(nextOffset) {
      loadingCustomers = true;
      render();
      try {
        const cust = await R.api.superadminCustomers({
          branch_id: branchId || undefined,
          search: search.trim() || undefined,
          transaction_outcome: outcome || undefined,
          limit: SA.LIST_PAGE_SIZE,
          offset: nextOffset,
        });
        if (destroyed) return;
        customers = cust || { items: [], total: 0 };
        selectedCustomerKeys = [];
      } catch (loadError) {
        if (!destroyed) notice = { tone: "danger", message: R.errorMessage(loadError) };
      } finally {
        if (!destroyed) { loadingCustomers = false; render(); }
      }
    }
    async function loadStaffDirectory(nextOffset) {
      loadingStaff = true;
      render();
      try {
        const res = await R.api.superadminStaffDirectory({
          branch: staffBranchFilter.trim() || undefined,
          search: staffSearch.trim() || undefined,
          limit: SA.LIST_PAGE_SIZE,
          offset: nextOffset,
        });
        if (destroyed) return;
        staffList = res;
      } catch (loadError) {
        if (!destroyed) notice = { tone: "danger", message: R.errorMessage(loadError) };
      } finally {
        if (!destroyed) { loadingStaff = false; render(); }
      }
    }
    async function syncBranchStaffNow() {
      if (!syncBranchId) return;
      syncingStaff = true; notice = null;
      render();
      try {
        const res = await R.api.superadminSyncBranchStaff(syncBranchId);
        if (destroyed) return;
        const matchedText = res.matched_branch_labels && res.matched_branch_labels.length ? ` (${res.matched_branch_labels.join(", ")})` : "";
        notice = { tone: "success", message: `Sinkronisasi ${res.branch_name}${matchedText}: ${res.created_count} staf baru ditambahkan berstatus Nonaktif (${res.skipped_count} sudah ada). Password default: ${res.default_password}` };
      } catch (syncError) {
        if (!destroyed) notice = { tone: "danger", message: R.errorMessage(syncError) };
      } finally {
        if (!destroyed) { syncingStaff = false; render(); }
      }
    }
    async function syncDirectoryNow() {
      syncingDirectory = true; notice = null;
      render();
      try {
        const res = await R.api.superadminSyncStaffDirectory();
        if (destroyed) return;
        notice = { tone: "success", message: `Sinkronisasi Data Staff ke PostgreSQL selesai: ${res.total} total (${res.created} baru, ${res.updated} diperbarui, ${res.deleted} dihapus).` };
        syncingDirectory = false;
        await loadStaffDirectory(staffOffset);
        return;
      } catch (syncError) {
        if (!destroyed) notice = { tone: "danger", message: R.errorMessage(syncError) };
      } finally {
        if (!destroyed) { syncingDirectory = false; render(); }
      }
    }
    async function copyText(value, tag) {
      try {
        await navigator.clipboard.writeText(value);
        copiedText = tag;
        render();
        if (copyTimer) clearTimeout(copyTimer);
        copyTimer = window.setTimeout(() => { copyTimer = null; if (copiedText === tag) { copiedText = null; if (!destroyed) render(); } }, 2000);
      } catch {
        notice = { tone: "danger", message: "Gagal menyalin ke clipboard." };
        render();
      }
    }
    async function saveConfig(opts) {
      const o = opts || {};
      saving = true; notice = null;
      render();
      try {
        const updated = await R.api.superadminUpdateCustomerApiConfig({
          enabled: o.clearKey ? false : enabled,
          api_key_label: label.trim() || "Integrasi Eksternal",
          notes: notes.trim(),
          rate_limit_per_minute: Math.max(1, Math.min(10000, Number(rateLimitRpm) || 60)),
          daily_quota: Math.max(0, Math.min(1000000, Number(dailyQuota) || 0)),
          max_limit_per_request: Math.max(1, Math.min(500, Number(maxLimitRows) || 100)),
          max_response_kb: Math.max(32, Math.min(10240, Number(maxResponseKb) || 512)),
          allowed_ips: allowedIps.trim(),
          api_key: !o.generateNewKey && !o.clearKey && manualKey.trim() ? manualKey.trim() : undefined,
          generate_new_key: Boolean(o.generateNewKey),
          clear_key: Boolean(o.clearKey),
        });
        if (destroyed) return;
        config = updated;
        enabled = String(updated.enabled) === "true" || updated.enabled === true;
        label = updated.api_key_label || "";
        notes = updated.notes || "";
        rateLimitRpm = String(updated.rate_limit_per_minute ?? "");
        dailyQuota = String(updated.daily_quota ?? "");
        maxLimitRows = String(updated.max_limit_per_request ?? "");
        maxResponseKb = String(updated.max_response_kb ?? "");
        allowedIps = updated.allowed_ips || "";
        manualKey = "";
        revealedKey = updated.plain_api_key ?? null;
        notice = {
          tone: "success",
          message: o.generateNewKey
            ? "API Key baru berhasil dibuat dan disimpan. Segera salin key di bawah."
            : o.clearKey
              ? "API Key dihapus dan akses eksternal dinonaktifkan."
              : "Pengaturan API Data Customer berhasil disimpan.",
        };
      } catch (saveError) {
        if (!destroyed) notice = { tone: "danger", message: R.errorMessage(saveError) };
      } finally {
        if (!destroyed) { saving = false; render(); }
      }
    }
    function exportCsv() {
      const list = customerItems();
      if (!list.length) return;
      const headers = ["Cabang", "Kode Cabang", "Nama Customer", "No WA/HP", "Total Kunjungan", "Selesai", "Bertransaksi", "Tidak Transaksi", "Kunjungan Terakhir", "Tiket Terakhir", "Layanan Terakhir", "Hasil XRF", "Rating"];
      const escapeCsv = (v) => `"${String(v ?? "").replace(/"/g, '""')}"`;
      const rows = list.map((c) => [
        c.branch_name, c.branch_code, c.customer_name ?? "", c.phone ?? "", c.total_visits, c.completed_visits,
        c.transacted_count, c.no_transaction_count, c.last_visit_at, c.last_ticket_code ?? "", c.last_service_name ?? "",
        c.last_xrf_result ?? "", c.last_rating ?? "",
      ].map(escapeCsv).join(","));
      const csv = [headers.map(escapeCsv).join(","), ...rows].join("\n");
      const blob = new Blob([csv], { type: "text/csv;charset=utf-8;" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = `data-customer-rei-${new Date().toISOString().slice(0, 10)}.csv`;
      a.click();
      URL.revokeObjectURL(url);
    }
    function renderModal() {
      if (destroyed) return;
      if (!deleteCustomerConfirm) { if (ctx.modal.open) ctx.modal.close(); return; }
      const mode = deleteCustomerConfirm.mode;
      const totalCount = customerTotal();
      const title = mode === "single"
        ? `Hapus data customer ${deleteCustomerConfirm.item.customer_name || deleteCustomerConfirm.item.phone || "ini"}?`
        : mode === "selected"
          ? `Hapus ${deleteCustomerConfirm.keys.length} customer terpilih?`
          : `Hapus semua ${totalCount} data customer?`;
      const description = mode === "single"
        ? `Seluruh riwayat antrian milik ${deleteCustomerConfirm.item.customer_name || "-"} (${deleteCustomerConfirm.item.phone || "-"}) di ${deleteCustomerConfirm.item.branch_name} akan dihapus permanen.`
        : mode === "selected"
          ? `Seluruh riwayat antrian untuk ${deleteCustomerConfirm.keys.length} customer yang diceklis akan dihapus permanen.`
          : `Seluruh riwayat antrian untuk ${totalCount} customer sesuai filter saat ini akan dihapus permanen.`;
      ctx.modal.render({
        title, description, size: "sm",
        body: C.alert("warning", "Tindakan ini tidak dapat dibatalkan. Pastikan data yang dipilih sudah benar."),
        footer: `${C.button({ variant: "outline", label: "Batal", disabled: deletingCustomers, attrs: "data-modal-close" })}${C.button({ variant: "danger", icon: "trash", label: mode === "all" ? "Ya, Hapus Semua" : "Ya, Hapus", loading: deletingCustomers, attrs: "data-api-delete-confirm" })}`,
        onClose: () => { if (!deletingCustomers) { deleteCustomerConfirm = null; ctx.modal.close(); } },
        onEscape: () => { if (!deletingCustomers) { deleteCustomerConfirm = null; ctx.modal.close(); } },
      }, "api-customer-delete", true);
    }
    async function executeDeleteCustomers() {
      if (!deleteCustomerConfirm) return;
      deletingCustomers = true; notice = null;
      render(); renderModal();
      try {
        let res;
        if (deleteCustomerConfirm.mode === "single") {
          const item = deleteCustomerConfirm.item;
          res = await R.api.superadminBulkDeleteCustomers({ customers: [{ branch_id: item.branch_id, phone: item.phone, customer_name: item.customer_name }] });
        } else if (deleteCustomerConfirm.mode === "selected") {
          const keys = deleteCustomerConfirm.keys;
          const chosen = customerItems().filter((item) => keys.includes(customerRowKey(item)));
          res = await R.api.superadminBulkDeleteCustomers({ customers: chosen.map((item) => ({ branch_id: item.branch_id, phone: item.phone, customer_name: item.customer_name })) });
        } else {
          res = await R.api.superadminBulkDeleteCustomers({ delete_all: true, branch_id: branchId || undefined, search: search.trim() || undefined, transaction_outcome: outcome || undefined });
        }
        if (destroyed) return;
        deleteCustomerConfirm = null;
        selectedCustomerKeys = [];
        notice = { tone: "success", message: `${res.deleted_count} riwayat data customer berhasil dihapus.` };
        deletingCustomers = false;
        ctx.modal.close();
        offset = 0;
        await loadCustomers(0);
      } catch (delError) {
        if (destroyed) return;
        notice = { tone: "danger", message: R.errorMessage(delError) };
        deleteCustomerConfirm = null;
        deletingCustomers = false;
        ctx.modal.close();
        render();
      }
    }
    function toggleSelectAllCustomers() {
      const list = customerItems();
      const selectedSet = new Set(selectedCustomerKeys);
      const allSelected = list.length > 0 && list.every((item) => selectedSet.has(customerRowKey(item)));
      selectedCustomerKeys = allSelected ? [] : list.map(customerRowKey);
      render();
    }
    function toggleSelectCustomer(key) {
      selectedCustomerKeys = selectedCustomerKeys.includes(key) ? selectedCustomerKeys.filter((k) => k !== key) : selectedCustomerKeys.concat([key]);
      render();
    }

    function render() {
      if (destroyed) return;
      if (loading) { SA.paint(container, C.loading("Memuat pengaturan API & data customer...")); return; }
      if (error) { SA.paint(container, C.errorState(error, "data-api-retry")); return; }
      const origin = window.location.origin;
      const fullEndpoint = `${origin}${(config && config.endpoint_path) || "/api/external/customers"}`;
      const fullStaffEndpoint = `${origin}${(config && config.staff_endpoint_path) || "/api/external/staff"}`;
      const hasKey = Boolean(config && config.has_api_key);
      const keyValue = revealedKey ?? "<API_KEY_ANDA>";
      const curlCmd = `curl -H "X-API-Key: ${keyValue}" "${fullEndpoint}?limit=50"`;
      const curlDisplay = `curl -H "X-API-Key: ${keyValue}" \\\n  "${fullEndpoint}?limit=50"`;
      const c = config || {};
      const apiEnabled = Boolean(c.enabled);

      let html = `<div class="space-y-6">${C.pageHeader({ eyebrow: "Khusus Superadmin", title: "API", description: "Simpan dan kelola API Key khusus Superadmin untuk akses integrasi data lintas cabang.", actions: `<div class="flex flex-wrap gap-2">${R.badgeHtml("gold", `${R.icon("lock")}Akses Superadmin`)}${R.badgeHtml(apiEnabled ? "success" : "neutral", apiEnabled ? "API Aktif" : "API Nonaktif")}</div>` })}`;
      if (notice) html += C.alert(notice.tone, esc(notice.message));
      html += `<div class="grid gap-6 lg:grid-cols-12">`;

      // Config card
      let form = `<div class="flex flex-wrap items-start justify-between gap-3"><div><h2 class="text-base font-black text-ink">Simpan &amp; Kelola API Key</h2><p class="mt-1 text-xs text-muted">Key dienkripsi di database dan hanya dapat dilihat atau diubah oleh akun Superadmin.</p></div>${hasKey ? R.badgeHtml("info", esc(config.api_key_masked || "")) : R.badgeHtml("neutral", "Belum ada key")}</div>`;
      form += `<form id="sa-api-form" class="mt-5 space-y-4"><label class="flex items-start gap-3 rounded-xl border border-line bg-slate-50/70 p-4"><input id="sa-api-enabled" type="checkbox"${enabled ? " checked" : ""} class="mt-0.5 h-4 w-4 rounded border-line text-brand focus:ring-brand"><span><span class="text-sm font-extrabold text-ink">Aktifkan API Eksternal</span><span class="mt-0.5 block text-xs text-muted">Jika nonaktif, seluruh request ke endpoint eksternal otomatis ditolak meskipun membawa key lama.</span></span></label>`;
      form += `<div class="grid gap-4 sm:grid-cols-2">${C.field({ label: "Label integrasi", htmlFor: "sa-api-label", children: C.input({ id: "sa-api-label", value: label, maxLength: 120, placeholder: "Contoh: CRM / ERP Pusat" }) })}${C.field({ label: "API Key baru (opsional)", htmlFor: "sa-api-key", hint: "Minimal 16 karakter jika isi manual, atau klik Generate Key Baru.", children: C.input({ id: "sa-api-key", type: "password", value: manualKey, maxLength: 200, placeholder: "Kosongkan jika tetap pakai key saat ini" }) })}</div>`;
      form += C.field({ label: "Catatan sistem / penggunaan", htmlFor: "sa-api-notes", children: C.input({ id: "sa-api-notes", value: notes, maxLength: 500, placeholder: "Misal: Dipakai untuk sinkronisasi CRM harian" }) });
      form += `<div class="space-y-4 rounded-2xl border border-line bg-slate-50/70 p-4"><div><p class="text-xs font-black uppercase tracking-wider text-ink">Pembatasan API &amp; Bandwidth</p><p class="mt-0.5 text-xs text-muted">Batasi kecepatan request, kuota harian, ukuran payload/bandwidth, dan IP yang diizinkan agar server tetap ringan.</p></div><div class="grid gap-4 sm:grid-cols-2">${C.field({ label: "Rate limit (req/menit)", htmlFor: "sa-api-rpm", children: C.input({ id: "sa-api-rpm", type: "number", min: 1, max: 10000, value: rateLimitRpm }) })}${C.field({ label: "Kuota harian (req/hari)", htmlFor: "sa-api-quota", hint: "Isi 0 jika tanpa batas harian.", children: C.input({ id: "sa-api-quota", type: "number", min: 0, max: 1000000, value: dailyQuota }) })}${C.field({ label: "Maks baris per request", htmlFor: "sa-api-max-rows", hint: "Maksimal 500 baris.", children: C.input({ id: "sa-api-max-rows", type: "number", min: 1, max: 500, value: maxLimitRows }) })}${C.field({ label: "Batas bandwidth / response (KB)", htmlFor: "sa-api-max-kb", hint: "32 KB \u2013 10240 KB per request.", children: C.input({ id: "sa-api-max-kb", type: "number", min: 32, max: 10240, value: maxResponseKb }) })}</div>${C.field({ label: "Whitelist IP (opsional)", htmlFor: "sa-api-ips", hint: "Pisahkan dengan koma, contoh: 103.10.20.30, 127.0.0.1. Kosongkan untuk izinkan semua IP dengan key valid.", children: C.input({ id: "sa-api-ips", value: allowedIps, maxLength: 500, placeholder: "Semua IP (kosong)" }) })}</div>`;
      if (revealedKey) {
        form += `<div class="rounded-2xl border border-emerald-200 bg-emerald-50 p-4"><p class="text-xs font-extrabold uppercase tracking-wider text-emerald-900">API Key Baru (Simpan sekarang, hanya tampil 1x)</p><div class="mt-2 flex flex-wrap items-center gap-2"><code class="flex-1 break-all rounded-xl bg-white px-3 py-2 font-mono text-xs font-bold text-ink">${esc(revealedKey)}</code>${C.button({ type: "button", size: "sm", variant: "outline", label: copiedText === "key" ? "Tersalin" : "Salin Key", attrs: 'data-api-copy="key"' })}</div></div>`;
      }
      form += `<div class="flex flex-wrap gap-2 pt-2">${C.button({ type: "submit", loading: saving, label: "Simpan Pengaturan API", attrs: 'form="sa-api-form"' })}${C.button({ type: "button", variant: "gold", loading: saving, label: "Generate Key Baru", attrs: 'data-api-action="generate"' })}${hasKey ? C.button({ type: "button", variant: "danger", loading: saving, label: "Hapus Key", attrs: 'data-api-action="clear"' }) : ""}</div></form>`;
      html += C.card(form, "p-6 lg:col-span-7");

      // Docs card
      let docs = `<h2 class="text-base font-black text-ink">Endpoint &amp; Dokumentasi Singkat</h2><p class="mt-1 text-xs text-muted">Gunakan endpoint berikut dari aplikasi eksternal dengan header <code class="font-mono font-bold">X-API-Key</code>.</p><div class="mt-4 space-y-3 text-xs">`;
      docs += `<div class="rounded-xl border border-line bg-slate-50 p-3"><p class="font-extrabold uppercase tracking-wider text-muted">Endpoint GET Customer</p><div class="mt-1.5 flex items-center gap-2"><code class="flex-1 break-all font-mono font-bold text-brand">${esc(fullEndpoint)}</code>${C.button({ type: "button", size: "sm", variant: "ghost", label: copiedText === "url" ? "Tersalin" : "Salin", attrs: 'data-api-copy="url"' })}</div></div>`;
      docs += `<div class="rounded-xl border border-line bg-slate-50 p-3"><p class="font-extrabold uppercase tracking-wider text-muted">Endpoint GET Staff</p><div class="mt-1.5 flex items-center gap-2"><code class="flex-1 break-all font-mono font-bold text-brand">${esc(fullStaffEndpoint)}</code>${C.button({ type: "button", size: "sm", variant: "ghost", label: copiedText === "staff-url" ? "Tersalin" : "Salin", attrs: 'data-api-copy="staff-url"' })}</div></div>`;
      docs += `<div class="rounded-xl border border-line bg-slate-50 p-3"><p class="font-extrabold uppercase tracking-wider text-muted">Parameter Opsional</p><p class="mt-1 font-mono text-[11px] text-ink">?branch_id=&amp;search=&amp;date_from=YYYY-MM-DD&amp;date_to=YYYY-MM-DD&amp;transaction_outcome=transacted|no_transaction&amp;limit=50&amp;offset=0</p></div>`;
      docs += `<div class="rounded-xl border border-line bg-navy p-3 text-slate-100"><div class="flex items-center justify-between"><span class="text-[10px] font-extrabold uppercase tracking-wider text-gold">Contoh cURL</span>${C.button({ type: "button", size: "sm", variant: "ghost", className: "text-white hover:bg-white/10", label: copiedText === "curl" ? "Tersalin" : "Salin", attrs: 'data-api-copy="curl"' })}</div><pre class="mt-2 overflow-x-auto font-mono text-[11px] leading-relaxed text-slate-200">${esc(curlDisplay)}</pre></div>`;
      docs += `<dl class="divide-y divide-line pt-1">${SA.detail("Request hari ini", `${esc(String(c.daily_requests_used ?? 0))} / ${(c.daily_quota ?? 0) > 0 ? esc(String(c.daily_quota)) : "Tanpa batas"}`)}${SA.detail("Bandwidth hari ini", `${((c.daily_bytes_used ?? 0) / 1024).toFixed(1)} KB`)}${SA.detail("Batas saat ini", `${esc(String(c.rate_limit_per_minute ?? 60))} req/mnt \u00b7 ${esc(String(c.max_response_kb ?? 512))} KB/req`)}${SA.detail("Terakhir diperbarui", c.updated_at ? esc(R.formatDateTime(c.updated_at)) : "Belum pernah")}${SA.detail("Terakhir dipakai API", c.last_used_at ? esc(R.formatDateTime(c.last_used_at)) : "Belum pernah")}</dl></div>`;
      html += C.card(docs, "p-6 lg:col-span-5");
      html += `</div>`;

      // Tabs
      html += `<div class="flex flex-wrap gap-2">${C.button({ type: "button", variant: dataTab === "customers" ? "primary" : "outline", size: "sm", label: "Data Customer", attrs: 'data-api-tab="customers"' })}${C.button({ type: "button", variant: dataTab === "staff" ? "primary" : "outline", size: "sm", label: "Data Staff", attrs: 'data-api-tab="staff"' })}</div>`;

      if (dataTab === "customers") {
        const list = customerItems();
        const totalCount = customerTotal();
        const selectedSet = new Set(selectedCustomerKeys);
        const allSelected = list.length > 0 && list.every((item) => selectedSet.has(customerRowKey(item)));
        const branchOpts = [{ value: "", label: "Semua cabang" }].concat(branches.map((b) => ({ value: String(b.id), label: b.name })));
        let inner = `<div class="flex flex-col gap-4 border-b border-line p-6 sm:flex-row sm:items-end sm:justify-between"><div><h2 class="text-base font-black text-ink">Data Customer Lintas Cabang</h2><p class="mt-1 text-xs text-muted">Data teragregasi per pelanggan dari seluruh cabang (hanya dapat diakses Superadmin).</p></div><div class="flex flex-wrap gap-2">${C.button({ type: "button", variant: "danger", size: "sm", icon: "trash", disabled: selectedCustomerKeys.length === 0 || deletingCustomers, label: `Hapus terpilih (${selectedCustomerKeys.length})`, attrs: "data-api-customer-delete-selected" })}${C.button({ type: "button", variant: "outline", size: "sm", icon: "trash", disabled: !totalCount || deletingCustomers, className: "border-red-200 text-red-700 hover:bg-red-50", label: `Hapus semua (${totalCount})`, attrs: "data-api-customer-delete-all" })}${C.button({ type: "button", variant: "outline", size: "sm", disabled: !list.length, label: "Export CSV", attrs: "data-api-export" })}${C.button({ type: "button", variant: "outline", size: "sm", icon: "refresh", loading: loadingCustomers, label: "Segarkan", attrs: "data-api-customers-refresh" })}</div></div>`;
        inner += `<div class="grid gap-3 border-b border-line bg-slate-50/70 p-4 sm:grid-cols-4">${C.select({ value: branchId, options: branchOpts, attrs: 'aria-label="Filter cabang customer" data-api-filter="branch"' })}${C.select({ value: outcome, options: [{ value: "", label: "Semua hasil transaksi" }, { value: "transacted", label: "Bertransaksi" }, { value: "no_transaction", label: "Tidak bertransaksi" }], attrs: 'aria-label="Filter hasil transaksi" data-api-filter="outcome"' })}${C.input({ value: search, placeholder: "Cari nama atau no HP/WA...", attrs: 'aria-label="Cari nama atau no WA" data-api-search data-paint-focus="api-search"' })}${C.button({ type: "button", loading: loadingCustomers, label: "Terapkan Filter", attrs: "data-api-apply" })}</div>`;
        inner += `<div class="overflow-x-auto"><table class="w-full min-w-[900px] border-collapse"><thead><tr class="border-b border-line bg-slate-50/70"><th class="w-10 px-4 py-3 text-left"><input type="checkbox" aria-label="Pilih semua customer di halaman ini"${allSelected ? " checked" : ""} data-api-select-all="" class="h-4 w-4 rounded border-line text-brand focus:ring-brand"></th><th class="${C.TABLE_HEAD}">Customer</th><th class="${C.TABLE_HEAD}">Cabang</th><th class="${C.TABLE_HEAD}">Kunjungan</th><th class="${C.TABLE_HEAD}">Transaksi</th><th class="${C.TABLE_HEAD}">Terakhir</th><th class="${C.TABLE_HEAD}">Hasil XRF</th><th class="${C.TABLE_HEAD} text-right">Aksi</th></tr></thead><tbody class="divide-y divide-line">`;
        if (list.length) {
          for (const item of list) {
            const key = customerRowKey(item);
            const checked = selectedSet.has(key);
            inner += `<tr class="hover:bg-slate-50/60${checked ? " bg-red-50/40" : ""}"><td class="w-10 px-4 py-3"><input type="checkbox" aria-label="Pilih customer ${esc(item.customer_name || item.phone || "tanpa nama")}"${checked ? " checked" : ""} data-api-select="${esc(key)}" class="h-4 w-4 rounded border-line text-brand focus:ring-brand"></td><td class="${C.TABLE_CELL}"><p class="font-extrabold text-ink">${esc(item.customer_name || "Tanpa nama")}</p><p class="font-mono text-xs text-muted">${esc(item.phone || "-")}</p></td><td class="${C.TABLE_CELL}"><p class="font-bold text-ink">${esc(R.formatBranchDisplayName(item.branch_name))}</p><p class="text-xs text-muted">${esc(item.branch_code)}</p></td><td class="${C.TABLE_CELL}"><p class="font-extrabold text-ink">${esc(String(item.total_visits))}x</p><p class="text-xs text-muted">${esc(String(item.completed_visits))} selesai</p></td><td class="${C.TABLE_CELL}"><div class="flex flex-wrap gap-1.5">${R.badgeHtml("success", `${esc(String(item.transacted_count))} transaksi`)}${item.no_transaction_count > 0 ? R.badgeHtml("neutral", `${esc(String(item.no_transaction_count))} batal/tidak`) : ""}</div></td><td class="${C.TABLE_CELL}"><p class="font-bold text-ink">${esc(item.last_ticket_code || "-")} \u00b7 ${esc(item.last_service_name || "-")}</p><p class="text-xs text-muted">${esc(R.formatDateTime(item.last_visit_at))}</p></td><td class="${C.TABLE_CELL}"><p class="text-xs font-bold text-ink">${item.last_xrf_result ? `XRF: ${esc(item.last_xrf_result)}` : "-"}</p></td><td class="${C.TABLE_CELL} text-right">${C.button({ type: "button", size: "sm", variant: "ghost", icon: "trash", className: "text-red-600 hover:bg-red-50 hover:text-red-700", label: "Hapus", attrs: `data-api-customer-delete="${esc(key)}"` })}</td></tr>`;
          }
        } else {
          inner += `<tr><td colspan="8" class="px-4 py-10 text-center text-sm font-semibold text-muted">Belum ada data customer sesuai filter.</td></tr>`;
        }
        inner += `</tbody></table></div>`;
        inner += SA.listPagination({ offset, total: totalCount, limit: SA.LIST_PAGE_SIZE, loading: loadingCustomers, label: "Paginasi data customer", noun: "customer" });
        html += C.card(inner, "overflow-hidden");
      } else {
        const staffItems = (staffList && staffList.items) || [];
        let inner = `<div class="flex flex-col gap-4 border-b border-line p-6 sm:flex-row sm:items-end sm:justify-between"><div><div class="flex flex-wrap items-center gap-2"><h2 class="text-base font-black text-ink">Data Staff &amp; Sinkronisasi Cabang</h2>${staffList && staffList.source === "postgres_fallback" ? R.badgeHtml("warning", "Cadangan PostgreSQL") : staffList && staffList.synced_at ? R.badgeHtml("success", `Tersinkron \u00b7 ${esc(R.formatDateTime(staffList.synced_at))}`) : ""}</div></div><div class="flex flex-wrap gap-2">${C.button({ type: "button", variant: "primary", size: "sm", icon: "refresh", loading: syncingDirectory, label: "Sinkronkan Sekarang", attrs: "data-api-sync-directory" })}${C.button({ type: "button", variant: "outline", size: "sm", icon: "refresh", loading: loadingStaff, label: "Muat Ulang", attrs: "data-api-staff-reload" })}</div></div>`;
        inner += `<div class="flex flex-col gap-3 border-b border-line bg-amber-50/60 p-4 sm:flex-row sm:items-end"><div class="flex-1"><label for="sa-sync-branch" class="mb-1 block text-xs font-extrabold text-ink">Sinkronkan staf ke cabang (untuk cabang yang sudah ada)</label>${C.select({ id: "sa-sync-branch", value: syncBranchId, options: branches.map((b) => ({ value: String(b.id), label: `${b.name} (${b.code})` })), attrs: "data-api-sync-branch" })}</div>${C.button({ type: "button", variant: "gold", loading: syncingStaff, disabled: !syncBranchId, label: "Sinkronkan Staf (Nonaktif)", attrs: "data-api-sync-staff" })}</div>`;
        inner += `<div class="grid gap-3 border-b border-line bg-slate-50/70 p-4 sm:grid-cols-3">${C.input({ value: staffBranchFilter, placeholder: "Filter cabang (mis. Petojo, Cikini)...", attrs: 'aria-label="Filter cabang staff" data-api-staff-branch data-paint-focus="api-staff-branch"' })}${C.input({ value: staffSearch, placeholder: "Cari nama, NIP, posisi, email...", attrs: 'aria-label="Cari nama, NIP, atau email" data-api-staff-search data-paint-focus="api-staff-search"' })}${C.button({ type: "button", loading: loadingStaff, label: "Cari Data Staff", attrs: "data-api-staff-apply" })}</div>`;
        inner += `<div class="overflow-x-auto"><table class="w-full min-w-[820px] border-collapse"><thead><tr class="border-b border-line bg-slate-50/70"><th class="${C.TABLE_HEAD}">NIP &amp; Nama</th><th class="${C.TABLE_HEAD}">Cabang / Divisi</th><th class="${C.TABLE_HEAD}">Posisi</th><th class="${C.TABLE_HEAD}">Email &amp; No HP</th><th class="${C.TABLE_HEAD}">Perusahaan</th></tr></thead><tbody class="divide-y divide-line">`;
        if (staffItems.length) {
          for (const item of staffItems) {
            inner += `<tr class="hover:bg-slate-50/60"><td class="${C.TABLE_CELL}"><p class="font-extrabold text-ink">${esc(item.name)}</p><p class="font-mono text-xs text-muted">${esc(item.nip)}</p></td><td class="${C.TABLE_CELL}"><p class="font-bold text-ink">${esc(item.branch_label || "-")}</p><p class="text-xs text-muted">${esc(item.sub_division || "-")}</p></td><td class="${C.TABLE_CELL}">${esc(item.position || "-")}</td><td class="${C.TABLE_CELL}"><p class="text-xs font-bold text-ink">${esc(item.email)}</p><p class="font-mono text-xs text-muted">${esc(item.phone || "-")}</p></td><td class="${C.TABLE_CELL}">${R.badgeHtml("info", esc(item.company || "-"))}</td></tr>`;
          }
        } else {
          inner += `<tr><td colspan="5" class="px-4 py-10 text-center text-sm font-semibold text-muted">${loadingStaff ? "Memuat data staff..." : "Tidak ada data staff sesuai filter."}</td></tr>`;
        }
        inner += `</tbody></table></div>`;
        inner += SA.listPagination({ offset: staffOffset, total: (staffList && staffList.total) || 0, limit: SA.LIST_PAGE_SIZE, loading: loadingStaff, label: "Paginasi data staff", noun: "staf" });
        html += C.card(inner, "overflow-hidden");
      }
      html += `</div>`;
      SA.paint(container, html);
    }

    container.addEventListener("click", (event) => {
      if (event.target.closest("[data-api-retry]")) { void loadAll(); return; }
      const copyBtn = event.target.closest("[data-api-copy]");
      if (copyBtn) {
        const tag = copyBtn.getAttribute("data-api-copy");
        const origin = window.location.origin;
        const ep = `${origin}${(config && config.endpoint_path) || "/api/external/customers"}`;
        const sep = `${origin}${(config && config.staff_endpoint_path) || "/api/external/staff"}`;
        const keyValue = revealedKey ?? "<API_KEY_ANDA>";
        if (tag === "key" && revealedKey) void copyText(revealedKey, "key");
        else if (tag === "url") void copyText(ep, "url");
        else if (tag === "staff-url") void copyText(sep, "staff-url");
        else if (tag === "curl") void copyText(`curl -H "X-API-Key: ${keyValue}" "${ep}?limit=50"`, "curl");
        return;
      }
      const action = event.target.closest("[data-api-action]");
      if (action) {
        if (saving) return;
        if (action.getAttribute("data-api-action") === "generate") void saveConfig({ generateNewKey: true });
        else void saveConfig({ clearKey: true });
        return;
      }
      const tab = event.target.closest("[data-api-tab]");
      if (tab) {
        dataTab = tab.getAttribute("data-api-tab");
        render();
        if (dataTab === "staff" && staffList === null && !loadingStaff) void loadStaffDirectory(0);
        return;
      }
      if (event.target.closest("[data-api-customers-refresh]")) { void loadCustomers(offset); return; }
      if (event.target.closest("[data-api-export]")) { exportCsv(); return; }
      if (event.target.closest("[data-api-apply]")) { offset = 0; void loadCustomers(0); return; }
      const delSelected = event.target.closest("[data-api-customer-delete-selected]");
      if (delSelected && !delSelected.disabled) { deleteCustomerConfirm = { mode: "selected", keys: selectedCustomerKeys.slice() }; renderModal(); return; }
      const delAll = event.target.closest("[data-api-customer-delete-all]");
      if (delAll && !delAll.disabled) { deleteCustomerConfirm = { mode: "all" }; renderModal(); return; }
      const delBtn = event.target.closest("[data-api-customer-delete]");
      if (delBtn) {
        const key = delBtn.getAttribute("data-api-customer-delete");
        const item = customerItems().find((row) => customerRowKey(row) === key);
        if (item) { deleteCustomerConfirm = { mode: "single", item }; renderModal(); }
        return;
      }
      if (event.target.closest("[data-api-select-all]")) return;
      if (event.target.closest("[data-api-sync-directory]")) { if (!syncingDirectory) void syncDirectoryNow(); return; }
      if (event.target.closest("[data-api-staff-reload]")) { void loadStaffDirectory(staffOffset); return; }
      if (event.target.closest("[data-api-sync-staff]")) { if (!syncingStaff) void syncBranchStaffNow(); return; }
      if (event.target.closest("[data-api-staff-apply]")) { staffOffset = 0; void loadStaffDirectory(0); return; }
      const prev = event.target.closest("[data-sa-page-prev]");
      if (prev && !prev.disabled) {
        if (dataTab === "customers") { offset = Math.max(0, offset - SA.LIST_PAGE_SIZE); void loadCustomers(offset); }
        else { staffOffset = Math.max(0, staffOffset - SA.LIST_PAGE_SIZE); void loadStaffDirectory(staffOffset); }
        return;
      }
      const next = event.target.closest("[data-sa-page-next]");
      if (next && !next.disabled) {
        if (dataTab === "customers") { offset = offset + SA.LIST_PAGE_SIZE; void loadCustomers(offset); }
        else { staffOffset = staffOffset + SA.LIST_PAGE_SIZE; void loadStaffDirectory(staffOffset); }
      }
    });
    container.addEventListener("input", (event) => {
      const t = event.target;
      if (!t || !t.id) return;
      if (t.id === "sa-api-label") label = t.value;
      else if (t.id === "sa-api-key") manualKey = t.value;
      else if (t.id === "sa-api-notes") notes = t.value;
      else if (t.id === "sa-api-rpm") rateLimitRpm = t.value;
      else if (t.id === "sa-api-quota") dailyQuota = t.value;
      else if (t.id === "sa-api-max-rows") maxLimitRows = t.value;
      else if (t.id === "sa-api-max-kb") maxResponseKb = t.value;
      else if (t.id === "sa-api-ips") allowedIps = t.value;
      else if (t.hasAttribute && t.hasAttribute("data-api-search")) search = t.value;
      else if (t.hasAttribute && t.hasAttribute("data-api-staff-branch")) staffBranchFilter = t.value;
      else if (t.hasAttribute && t.hasAttribute("data-api-staff-search")) staffSearch = t.value;
    });
    container.addEventListener("change", (event) => {
      const t = event.target;
      if (!t) return;
      if (t.id === "sa-api-enabled") { enabled = t.checked; return; }
      if (t.hasAttribute && t.hasAttribute("data-api-filter")) {
        const which = t.getAttribute("data-api-filter");
        if (which === "branch") branchId = t.value; else if (which === "outcome") outcome = t.value;
        return;
      }
      if (t.id === "sa-sync-branch") { syncBranchId = t.value; return; }
      if (t.hasAttribute && t.hasAttribute("data-api-select-all")) { toggleSelectAllCustomers(); return; }
      if (t.hasAttribute && t.hasAttribute("data-api-select")) { toggleSelectCustomer(t.getAttribute("data-api-select")); }
    });
    const onModalClick = (event) => {
      if (event.target.closest("[data-api-delete-confirm]")) void executeDeleteCustomers();
    };
    ctx.modal.host.addEventListener("click", onModalClick);
    render();
    void loadAll();
    return {
      destroy() {
        destroyed = true; req++;
        if (copyTimer) clearTimeout(copyTimer);
        ctx.modal.host.removeEventListener("click", onModalClick);
      },
    };
  }
  SA.register("api_customer", mountCustomerApi);
})();
