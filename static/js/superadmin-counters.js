(function () {
  "use strict";
  const R = window.REI;
  const C = window.REICommon;
  const SA = window.REISuperadmin;
  const esc = R.escapeHtml;

  function mountCountersForBranch(container, ctx, branchId) {
    const isSuperadmin = true;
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
      SA.paint(container, html);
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

  SA.registerCountersForBranch = mountCountersForBranch;
})();
