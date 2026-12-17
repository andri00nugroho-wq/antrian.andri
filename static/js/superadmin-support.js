(function () {
  "use strict";
  const R = window.REI;
  const C = window.REICommon;
  const SA = window.REISuperadmin;
  const esc = R.escapeHtml;

  // ---------------- Superadmin Global Tickets ----------------
  function mountTickets(container, ctx) {
    let destroyed = false;
    let branches = null;
    let branchesLoading = true;
    let branchesRefreshing = false;
    let branchesError = null;
    let branchFilter = "";
    let dateFilter = "";
    let statusFilter = "";
    let serviceFilter = "";
    let searchInput = "";
    let search = "";
    let offset = 0;
    let data = null;
    let loading = true;
    let refreshing = false;
    let error = null;
    let req = 0;
    let selectedTicket = null;
    let selectedIds = [];
    let deleteConfirm = null;
    let deleting = false;
    let deleteNotice = null;

    function hasFilters() { return Boolean(branchFilter || dateFilter || statusFilter || serviceFilter || search); }
    function pageItems() { return (data && data.items) || []; }
    function total() { return (data && data.total) || 0; }

    async function loadBranches(background) {
      if (background && branches) branchesRefreshing = true; else branchesLoading = true;
      branchesError = null;
      render();
      try {
        const result = await R.api.superadminBranches(!!background);
        if (destroyed) return;
        branches = result || { items: [] };
      } catch (err) {
        if (!destroyed) branchesError = err;
      } finally {
        if (!destroyed) { branchesLoading = false; branchesRefreshing = false; render(); }
      }
    }
    async function loadTickets(background) {
      const id = ++req;
      error = null;
      if (background && data) refreshing = true; else loading = true;
      render();
      try {
        const result = await R.api.superadminTickets({
          branch_id: branchFilter || undefined,
          date: dateFilter || undefined,
          status: statusFilter || undefined,
          service_code: serviceFilter || undefined,
          search: search || undefined,
          limit: SA.LIST_PAGE_SIZE,
          offset,
        });
        if (id !== req || destroyed) return;
        data = result || { items: [], total: 0 };
        selectedIds = [];
        const lastOffset = Math.max(0, (Math.ceil(total() / SA.LIST_PAGE_SIZE) - 1) * SA.LIST_PAGE_SIZE);
        if (offset > lastOffset) { offset = lastOffset; loading = false; refreshing = false; void loadTickets(false); return; }
      } catch (err) {
        if (id === req && !destroyed) error = err;
      } finally {
        if (id === req && !destroyed) { loading = false; refreshing = false; render(); }
      }
    }
    function renderModal() {
      if (destroyed) return;
      if (deleteConfirm) {
        let title, description;
        if (deleteConfirm.mode === "single") {
          title = `Hapus tiket ${deleteConfirm.ticket.ticket_code}?`;
          description = `Data pelanggan ${deleteConfirm.ticket.customer_name || "-"} (${deleteConfirm.ticket.phone || "-"}) untuk tiket ini akan dihapus permanen.`;
        } else if (deleteConfirm.mode === "selected") {
          title = `Hapus ${deleteConfirm.ids.length} data antrian terpilih?`;
          description = `${deleteConfirm.ids.length} data antrian pelanggan yang diceklis akan dihapus permanen.`;
        } else {
          title = hasFilters() ? `Hapus semua ${total()} data antrian sesuai filter?` : `Hapus semua ${total()} data antrian pelanggan?`;
          description = `Seluruh ${total()} data antrian pelanggan${hasFilters() ? " yang cocok dengan filter saat ini" : ""} akan dihapus permanen.`;
        }
        ctx.modal.render({
          title, description, size: "sm",
          body: C.alert("warning", "Tindakan ini tidak dapat dibatalkan. Pastikan data yang dipilih sudah benar."),
          footer: `${C.button({ variant: "outline", label: "Batal", disabled: deleting, attrs: "data-modal-close" })}${C.button({ variant: "danger", icon: "trash", label: deleteConfirm.mode === "all" ? "Ya, Hapus Semua" : "Ya, Hapus", loading: deleting, attrs: "data-ticket-delete-confirm" })}`,
          onClose: () => { if (!deleting) { deleteConfirm = null; renderModal(); } },
          onEscape: () => { if (!deleting) { deleteConfirm = null; renderModal(); } },
        }, "ticket-delete", true);
        return;
      }
      if (selectedTicket) {
        const ticket = selectedTicket;
        ctx.modal.render({
          title: `Tiket ${ticket.ticket_code}`,
          description: `${ticket.branch.name} · ${ticket.service.name}`,
          body: `<dl class="divide-y divide-line text-sm">${SA.detail("Pelanggan", esc(ticket.customer_name || "-"))}${SA.detail("Telepon", esc(ticket.phone || "-"))}${SA.detail("Status", esc(ticket.status))}${SA.detail("Waktu ambil", esc(R.formatDateTime(ticket.queued_at)))}${SA.detail("Hasil XRF", esc(ticket.xrf_result || "-"))}</dl>`,
          footer: `${C.button({ variant: "outline", label: "Tutup", attrs: "data-modal-close" })}${C.button({ variant: "danger", icon: "trash", label: "Hapus Data", attrs: "data-ticket-modal-delete" })}`,
          onClose: () => { selectedTicket = null; ctx.modal.close(); },
        }, `ticket-detail-${ticket.id}`, true);
        return;
      }
      if (ctx.modal.open) ctx.modal.close();
    }
    async function executeDelete() {
      if (!deleteConfirm) return;
      deleting = true; deleteNotice = null;
      renderModal();
      try {
        let res;
        if (deleteConfirm.mode === "single") {
          res = await R.api.superadminDeleteTicket(deleteConfirm.ticket.id);
          if (selectedTicket && String(selectedTicket.id) === String(deleteConfirm.ticket.id)) selectedTicket = null;
        } else if (deleteConfirm.mode === "selected") {
          res = await R.api.superadminBulkDeleteTickets({ ticket_ids: deleteConfirm.ids });
        } else {
          res = await R.api.superadminBulkDeleteTickets({
            delete_all: true,
            branch_id: branchFilter || undefined,
            ticket_date: dateFilter || undefined,
            status: statusFilter || undefined,
            service_code: serviceFilter || undefined,
            search: search || undefined,
          });
        }
        deleting = false; deleteConfirm = null; selectedIds = [];
        deleteNotice = { tone: "success", message: `${res.deleted_count} data antrian pelanggan berhasil dihapus.` };
        renderModal();
        render();
        await loadTickets(true);
      } catch (failure) {
        deleteNotice = { tone: "danger", message: R.errorMessage(failure) };
        deleting = false; deleteConfirm = null;
        renderModal();
        render();
      }
    }
    function toggleSelectAll() {
      const items = pageItems();
      const selectedSet = new Set(selectedIds);
      const allSelected = items.length > 0 && items.every((item) => selectedSet.has(String(item.id)));
      selectedIds = allSelected ? [] : items.map((item) => String(item.id));
      render();
    }
    function toggleSelectRow(id) {
      selectedIds = selectedIds.includes(id) ? selectedIds.filter((item) => item !== id) : selectedIds.concat([id]);
      render();
    }

    function render() {
      if (destroyed) return;
      const filters = hasFilters();
      const items = pageItems();
      const totalCount = total();
      const selectedSet = new Set(selectedIds);
      const allSelected = items.length > 0 && items.every((item) => selectedSet.has(String(item.id)));
      const branchItems = (branches && branches.items) || [];
      const branchOpts = [{ value: "", label: "Semua cabang" }].concat(branchItems.map((b) => ({ value: String(b.id), label: `${R.formatBranchDisplayName(b.name)} (${b.code})` })));
      let html = `<div>${C.pageHeader({ eyebrow: "Antrian seluruh cabang", title: "Antrian global", description: "Pantau dan kelola data antrian pelanggan di seluruh cabang.", actions: SA.refreshButton(refreshing || branchesRefreshing) })}`;
      if (deleteNotice) html += `<div class="mb-4">${C.alert(deleteNotice.tone, esc(deleteNotice.message))}</div>`;
      if (branchesError) html += `<div class="mb-4">${C.errorState(branchesError, "data-ticket-branches-retry")}</div>`;
      const formHtml = `<form data-ticket-form="" class="space-y-4 border-b border-line p-4 sm:p-5"><div class="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">${C.field({ label: "Cabang", htmlFor: "global-ticket-branch", children: C.select({ id: "global-ticket-branch", value: branchFilter, options: branchOpts, disabled: branchesLoading, attrs: `data-ticket-filter="branch"${branchesLoading ? ' aria-busy="true"' : ""}` }) })}${C.field({ label: "Tanggal", htmlFor: "global-ticket-date", children: C.input({ id: "global-ticket-date", type: "date", value: dateFilter, attrs: 'data-ticket-filter="date"' }) })}${C.field({ label: "Status", htmlFor: "global-ticket-status", children: C.select({ id: "global-ticket-status", value: statusFilter, options: [{ value: "", label: "Semua status" }].concat(SA.TICKET_STATUS_OPTIONS), attrs: 'data-ticket-filter="status"' }) })}${C.field({ label: "Layanan", htmlFor: "global-ticket-service", children: C.select({ id: "global-ticket-service", value: serviceFilter, options: [{ value: "", label: "Semua layanan" }].concat(SA.STANDARD_SERVICE_OPTIONS), attrs: 'data-ticket-filter="service"' }) })}</div><div class="flex flex-col gap-3 sm:flex-row sm:items-end">${C.field({ label: "Pencarian", htmlFor: "global-ticket-search", className: "min-w-0 flex-1", children: `<div class="relative">${C.input({ id: "global-ticket-search", value: searchInput, placeholder: "Kode tiket, nama, atau nomor telepon", maxLength: 120, className: "!pl-11", attrs: 'data-ticket-search-input data-paint-focus="ticket-search"' })}${R.icon("search", "pointer-events-none absolute left-3.5 top-1/2 -translate-y-1/2 text-muted")}</div>` })}<div class="flex gap-2">${C.button({ type: "submit", icon: "search", label: "Cari" })}${filters ? C.button({ type: "button", variant: "outline", label: "Reset", attrs: "data-ticket-reset" }) : ""}</div></div></form>`;
      let inner = "";
      if (loading) inner = C.loading("Memuat antrian global...");
      else if (error) inner = `<div class="p-6">${C.errorState(error, "data-ticket-retry")}</div>`;
      else if (data && items.length) {
        inner += `<div class="flex flex-wrap items-center justify-between gap-3 border-b border-line bg-slate-50/60 px-4 py-3 sm:px-5"><div class="flex flex-wrap items-center gap-3 text-xs font-semibold text-muted"><label class="inline-flex cursor-pointer items-center gap-2 text-ink"><input type="checkbox"${allSelected ? " checked" : ""} data-ticket-select-all="" class="h-4 w-4 rounded border-line text-brand focus:ring-brand"><span>Pilih semua di halaman (${items.length})</span></label>${selectedIds.length ? R.badgeHtml("info", `${selectedIds.length} dipilih`) : ""}</div><div class="flex flex-wrap items-center gap-2">${C.button({ type: "button", size: "sm", variant: "danger", icon: "trash", disabled: selectedIds.length === 0 || deleting, label: `Hapus terpilih (${selectedIds.length})`, attrs: "data-ticket-delete-selected" })}${C.button({ type: "button", size: "sm", variant: "outline", icon: "trash", disabled: totalCount === 0 || deleting, className: "border-red-200 text-red-700 hover:bg-red-50", label: filters ? `Hapus semua hasil filter (${totalCount})` : `Hapus semua (${totalCount})`, attrs: "data-ticket-delete-all" })}</div></div>`;
        inner += `<div class="overflow-x-auto"><table class="w-full min-w-[900px]"><thead class="bg-slate-50"><tr><th class="w-10 px-4 py-3 text-left"><input type="checkbox" aria-label="Pilih semua antrian di halaman ini"${allSelected ? " checked" : ""} data-ticket-select-all="" class="h-4 w-4 rounded border-line text-brand focus:ring-brand"></th><th class="${C.TABLE_HEAD}">Tiket</th><th class="${C.TABLE_HEAD}">Cabang</th><th class="${C.TABLE_HEAD}">Layanan</th><th class="${C.TABLE_HEAD}">Pelanggan</th><th class="${C.TABLE_HEAD}">Status</th><th class="${C.TABLE_HEAD}">Waktu</th><th class="${C.TABLE_HEAD} text-right">Aksi</th></tr></thead><tbody class="divide-y divide-line">`;
        for (const ticket of items) {
          const checked = selectedSet.has(String(ticket.id));
          inner += `<tr data-ticket-open="${esc(ticket.id)}" class="cursor-pointer hover:bg-slate-50/70${checked ? " bg-red-50/40" : ""}"><td class="w-10 px-4 py-3"><input type="checkbox" aria-label="Pilih tiket ${esc(ticket.ticket_code)}"${checked ? " checked" : ""} data-ticket-select="${esc(ticket.id)}" class="h-4 w-4 rounded border-line text-brand focus:ring-brand"></td><td class="${C.TABLE_CELL}"><p class="font-mono font-black text-brand">${esc(ticket.ticket_code)}</p><p class="text-[11px] text-muted">${esc(R.formatDate(ticket.ticket_date))}</p></td><td class="${C.TABLE_CELL}"><p class="font-bold">${esc(R.formatBranchDisplayName(ticket.branch.name))}</p><p class="text-[11px] text-muted">${esc(ticket.branch.code)}</p></td><td class="${C.TABLE_CELL}">${esc(ticket.service.name)}</td><td class="${C.TABLE_CELL}"><p class="font-bold">${esc(ticket.customer_name || "-")}</p><p class="font-mono text-[11px] text-muted">${esc(ticket.phone || "-")}</p></td><td class="${C.TABLE_CELL}">${R.ticketBadgeHtml(ticket.status)}</td><td class="${C.TABLE_CELL}"><p class="text-xs font-bold">${esc(R.formatTime(ticket.queued_at))}</p></td><td class="${C.TABLE_CELL} text-right">${C.button({ type: "button", size: "sm", variant: "ghost", icon: "trash", className: "text-red-600 hover:bg-red-50 hover:text-red-700", label: "Hapus", attrs: `data-ticket-delete="${esc(ticket.id)}" aria-label="Hapus tiket ${esc(ticket.ticket_code)}"` })}</td></tr>`;
        }
        inner += `</tbody></table></div>`;
      } else {
        inner += C.empty("ticket", "Belum ada tiket", "Tidak ada antrian yang sesuai dengan filter.");
      }
      inner += SA.listPagination({ offset, total: totalCount, limit: SA.LIST_PAGE_SIZE, loading, label: "Paginasi antrian global", noun: "tiket" });
      html += C.card(formHtml + inner, "overflow-hidden");
      html += `</div>`;
      SA.paint(container, html);
    }

    container.addEventListener("click", (event) => {
      if (event.target.closest("[data-sa-refresh]")) { void loadTickets(true); void loadBranches(true); return; }
      if (event.target.closest("[data-ticket-branches-retry]")) { void loadBranches(false); return; }
      if (event.target.closest("[data-ticket-retry]")) { void loadTickets(false); return; }
      if (event.target.closest("[data-ticket-reset]")) {
        branchFilter = ""; dateFilter = ""; statusFilter = ""; serviceFilter = ""; searchInput = ""; search = ""; offset = 0;
        void loadTickets(false);
        return;
      }
      if (event.target.closest("[data-ticket-delete-selected]")) {
        const btn = event.target.closest("[data-ticket-delete-selected]");
        if (btn.disabled) return;
        deleteConfirm = { mode: "selected", ids: selectedIds.slice() };
        renderModal();
        return;
      }
      if (event.target.closest("[data-ticket-delete-all]")) {
        const btn = event.target.closest("[data-ticket-delete-all]");
        if (btn.disabled) return;
        deleteConfirm = { mode: "all" };
        renderModal();
        return;
      }
      const del = event.target.closest("[data-ticket-delete]");
      if (del && data) {
        const ticket = pageItems().find((item) => String(item.id) === del.getAttribute("data-ticket-delete"));
        if (ticket) { deleteConfirm = { mode: "single", ticket }; renderModal(); }
        return;
      }
      if (event.target.closest("[data-ticket-select-all]")) return;
      if (event.target.closest("input,button,a,label")) return;
      const row = event.target.closest("[data-ticket-open]");
      if (row && data) {
        const ticket = pageItems().find((item) => String(item.id) === row.getAttribute("data-ticket-open"));
        if (ticket) { selectedTicket = ticket; renderModal(); }
        return;
      }
      const prev = event.target.closest("[data-sa-page-prev]");
      if (prev && !prev.disabled) { offset = Math.max(0, offset - SA.LIST_PAGE_SIZE); void loadTickets(false); return; }
      const next = event.target.closest("[data-sa-page-next]");
      if (next && !next.disabled) { offset = offset + SA.LIST_PAGE_SIZE; void loadTickets(false); return; }
    });
    container.addEventListener("input", (event) => {
      const t = event.target;
      if (t && t.id === "global-ticket-search") searchInput = t.value;
    });
    container.addEventListener("change", (event) => {
      const t = event.target;
      if (!t) return;
      if (t.id === "global-ticket-branch") { branchFilter = t.value; offset = 0; void loadTickets(false); return; }
      if (t.id === "global-ticket-date") { dateFilter = t.value; offset = 0; void loadTickets(false); return; }
      if (t.id === "global-ticket-status") { statusFilter = t.value; offset = 0; void loadTickets(false); return; }
      if (t.id === "global-ticket-service") { serviceFilter = t.value; offset = 0; void loadTickets(false); return; }
      if (t.hasAttribute && t.hasAttribute("data-ticket-select-all")) { toggleSelectAll(); return; }
      if (t.hasAttribute && t.hasAttribute("data-ticket-select")) { toggleSelectRow(t.getAttribute("data-ticket-select")); }
    });
    container.addEventListener("submit", (event) => {
      if (event.target && event.target.hasAttribute("data-ticket-form")) {
        event.preventDefault();
        search = searchInput.trim();
        offset = 0;
        void loadTickets(false);
      }
    });
    const onModalClick = (event) => {
      if (event.target.closest("[data-ticket-delete-confirm]")) void executeDelete();
      else if (event.target.closest("[data-ticket-modal-delete]") && selectedTicket) {
        deleteConfirm = { mode: "single", ticket: selectedTicket };
        renderModal();
      }
    };
    ctx.modal.host.addEventListener("click", onModalClick);
    render();
    void loadBranches(false);
    void loadTickets(false);
    return {
      destroy() {
        destroyed = true; req++;
        ctx.modal.host.removeEventListener("click", onModalClick);
      },
    };
  }
  SA.register("antrian", mountTickets);

  // ---------------- Superadmin Activity ----------------
  function mountActivity(container, ctx) {
    let destroyed = false;
    let branches = null;
    let branchesLoading = true;
    let branchesRefreshing = false;
    let branchFilter = "";
    let dateFilter = "";
    let actionFilter = "";
    let entityFilter = "";
    let searchInput = "";
    let search = "";
    let offset = 0;
    let data = null;
    let loading = true;
    let refreshing = false;
    let error = null;
    let req = 0;

    async function loadBranches(background) {
      if (background && branches) branchesRefreshing = true; else branchesLoading = true;
      render();
      try {
        const result = await R.api.superadminBranches(!!background);
        if (!destroyed) branches = result || { items: [] };
      } catch { /* ignore filter load errors */ }
      finally { if (!destroyed) { branchesLoading = false; branchesRefreshing = false; render(); } }
    }
    async function loadLogs(background) {
      const id = ++req;
      error = null;
      if (background && data) refreshing = true; else loading = true;
      render();
      try {
        const result = await R.api.superadminActivity({
          branch_id: branchFilter || undefined,
          date: dateFilter || undefined,
          action: actionFilter || undefined,
          entity_type: entityFilter || undefined,
          search: search || undefined,
          limit: SA.LIST_PAGE_SIZE,
          offset,
        });
        if (id !== req || destroyed) return;
        data = result || { items: [], total: 0 };
      } catch (err) {
        if (id === req && !destroyed) error = err;
      } finally {
        if (id === req && !destroyed) { loading = false; refreshing = false; render(); }
      }
    }
    function render() {
      if (destroyed) return;
      const items = (data && data.items) || [];
      const totalCount = (data && data.total) || 0;
      const branchOpts = [{ value: "", label: "Semua cabang" }].concat(((branches && branches.items) || []).map((b) => ({ value: String(b.id), label: `${R.formatBranchDisplayName(b.name)} (${b.code})` })));
      const formHtml = `<form data-activity-form="" class="space-y-4 border-b border-line p-4 sm:p-5"><div class="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">${C.field({ label: "Cabang", htmlFor: "global-activity-branch", children: C.select({ id: "global-activity-branch", value: branchFilter, options: branchOpts, disabled: branchesLoading, attrs: 'data-activity-filter="branch"' }) })}${C.field({ label: "Tanggal", htmlFor: "global-activity-date", children: C.input({ id: "global-activity-date", type: "date", value: dateFilter, attrs: 'data-activity-filter="date"' }) })}${C.field({ label: "Aksi", htmlFor: "global-activity-action", children: C.input({ id: "global-activity-action", value: actionFilter, placeholder: "Misal: branch.created", attrs: 'data-activity-filter="action" data-paint-focus="activity-action"' }) })}${C.field({ label: "Entitas", htmlFor: "global-activity-entity", children: C.input({ id: "global-activity-entity", value: entityFilter, placeholder: "Misal: branch, user", attrs: 'data-activity-filter="entity" data-paint-focus="activity-entity"' }) })}</div><div class="flex flex-col gap-3 sm:flex-row sm:items-end">${C.field({ label: "Pencarian", htmlFor: "global-activity-search", className: "min-w-0 flex-1", children: `<div class="relative">${C.input({ id: "global-activity-search", value: searchInput, placeholder: "Ringkasan, aktor, atau aksi", maxLength: 120, className: "!pl-11", attrs: 'data-activity-search-input data-paint-focus="activity-search"' })}${R.icon("search", "pointer-events-none absolute left-3.5 top-1/2 -translate-y-1/2 text-muted")}</div>` })}${C.button({ type: "submit", icon: "search", label: "Cari" })}</div></form>`;
      let inner = "";
      if (loading) inner = C.loading("Memuat log aktivitas...");
      else if (error) inner = `<div class="p-6">${C.errorState(error, "data-activity-retry")}</div>`;
      else if (items.length) inner = `<div class="p-5 sm:p-6"><ol class="relative ml-3 border-l-2 border-purple-100 pl-6">${items.map((a) => SA.activityTimelineItem(a)).join("")}</ol></div>`;
      else inner = C.empty("clockRotate", "Belum ada log", "Belum ada aktivitas yang tercatat.");
      inner += SA.listPagination({ offset, total: totalCount, limit: SA.LIST_PAGE_SIZE, loading, label: "Paginasi log aktivitas", noun: "aktivitas" });
      const html = `<div>${C.pageHeader({ eyebrow: "Audit trail", title: "Log aktivitas", description: "Rekam jejak perubahan konfigurasi, cabang, pengguna, dan operasional.", actions: SA.refreshButton(refreshing || branchesRefreshing) })}${C.card(formHtml + inner, "overflow-hidden")}</div>`;
      SA.paint(container, html);
    }

    container.addEventListener("click", (event) => {
      if (event.target.closest("[data-sa-refresh]")) { void loadLogs(true); void loadBranches(true); return; }
      if (event.target.closest("[data-activity-retry]")) { void loadLogs(false); return; }
      const prev = event.target.closest("[data-sa-page-prev]");
      if (prev && !prev.disabled) { offset = Math.max(0, offset - SA.LIST_PAGE_SIZE); void loadLogs(false); return; }
      const next = event.target.closest("[data-sa-page-next]");
      if (next && !next.disabled) { offset = offset + SA.LIST_PAGE_SIZE; void loadLogs(false); return; }
    });
    container.addEventListener("input", (event) => {
      const t = event.target;
      if (!t) return;
      if (t.id === "global-activity-search") { searchInput = t.value; return; }
      if (t.id === "global-activity-action") { actionFilter = t.value; offset = 0; void loadLogs(false); return; }
      if (t.id === "global-activity-entity") { entityFilter = t.value; offset = 0; void loadLogs(false); }
    });
    container.addEventListener("change", (event) => {
      const t = event.target;
      if (!t) return;
      if (t.id === "global-activity-branch") { branchFilter = t.value; offset = 0; void loadLogs(false); return; }
      if (t.id === "global-activity-date") { dateFilter = t.value; offset = 0; void loadLogs(false); }
    });
    container.addEventListener("submit", (event) => {
      if (event.target && event.target.hasAttribute("data-activity-form")) {
        event.preventDefault();
        search = searchInput.trim();
        offset = 0;
        void loadLogs(false);
      }
    });
    render();
    void loadBranches(false);
    void loadLogs(false);
    return { destroy() { destroyed = true; req++; } };
  }
  SA.register("aktivitas", mountActivity);

  // ---------------- Superadmin Dial-ID Webhooks ----------------
  function mountWebhooks(container, ctx) {
    let destroyed = false;
    let offset = 0;
    let data = null;
    let loading = true;
    let refreshing = false;
    let error = null;
    let req = 0;

    async function load(background) {
      const id = ++req;
      error = null;
      if (background && data) refreshing = true; else loading = true;
      render();
      try {
        const result = await R.api.superadminDialIdWebhooks({ limit: SA.LIST_PAGE_SIZE, offset });
        if (id !== req || destroyed) return;
        data = result || { items: [], total: 0 };
      } catch (err) {
        if (id === req && !destroyed) error = err;
      } finally {
        if (id === req && !destroyed) { loading = false; refreshing = false; render(); }
      }
    }
    function render() {
      if (destroyed) return;
      const items = (data && data.items) || [];
      const totalCount = (data && data.total) || 0;
      let inner = "";
      if (loading) inner = C.loading("Memuat riwayat status WhatsApp...");
      else if (error) inner = `<div class="p-6">${C.errorState(error, "data-webhooks-retry")}</div>`;
      else if (items.length) {
        inner = `<div class="overflow-x-auto"><table class="w-full min-w-[900px]"><thead class="bg-slate-50"><tr>${["Status", "Waktu", "Aktivitas", "Kode Referensi", "Nomor pelanggan", "Pesan"].map((l) => `<th class="${C.TABLE_HEAD}">${l}</th>`).join("")}</tr></thead><tbody class="divide-y divide-line">${items.map((event) => `<tr><td class="${C.TABLE_CELL}">${R.badgeHtml("success", "Tersimpan")}</td><td class="${C.TABLE_CELL}"><time datetime="${esc(event.created_at)}" class="whitespace-nowrap text-xs font-bold">${esc(R.formatDateTime(event.created_at))}</time></td><td class="${C.TABLE_CELL}"><span class="font-mono text-xs">${esc(event.event_type)}</span></td><td class="${C.TABLE_CELL}"><span class="font-mono text-xs">${esc(event.message_id || event.provider_event_id)}</span></td><td class="${C.TABLE_CELL}"><span class="font-mono text-xs">${esc(SA.maskedWebhookPhone(event.customer_phone))}</span></td><td class="${C.TABLE_CELL}"><p class="max-w-[280px] truncate"${event.content ? ` title="${esc(event.content)}"` : ""}>${esc(event.content || "-")}</p></td></tr>`).join("")}</tbody></table></div>`;
      } else {
        inner = C.empty("clockRotate", "Belum ada catatan status WhatsApp", "Catatan aktivitas pengiriman pesan WhatsApp akan tampil di sini secara otomatis.");
      }
      inner += SA.listPagination({ offset, total: totalCount, limit: SA.LIST_PAGE_SIZE, loading, label: "Halaman riwayat WhatsApp", noun: "catatan" });
      const html = `<div>${C.pageHeader({ eyebrow: "Layanan WhatsApp", title: "Riwayat Status WhatsApp", description: "Catatan status pengiriman dan penerimaan pesan WhatsApp. Nomor pelanggan ditampilkan tersamarkan.", actions: SA.refreshButton(refreshing) })}${C.card(inner, "overflow-hidden")}</div>`;
      SA.paint(container, html);
    }

    container.addEventListener("click", (event) => {
      if (event.target.closest("[data-sa-refresh]")) { void load(true); return; }
      if (event.target.closest("[data-webhooks-retry]")) { void load(false); return; }
      const prev = event.target.closest("[data-sa-page-prev]");
      if (prev && !prev.disabled) { offset = Math.max(0, offset - SA.LIST_PAGE_SIZE); void load(false); return; }
      const next = event.target.closest("[data-sa-page-next]");
      if (next && !next.disabled) { offset = offset + SA.LIST_PAGE_SIZE; void load(false); return; }
    });
    render();
    void load(false);
    return { destroy() { destroyed = true; req++; } };
  }
  SA.register("webhooks", mountWebhooks);
})();
