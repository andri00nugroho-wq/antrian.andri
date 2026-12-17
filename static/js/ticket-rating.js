(function () {
  const R = window.REI;
  const root = document.querySelector("[data-rating-root]");
  if (!root) return;
  const token = root.getAttribute("data-token") || "";
  const card = "rounded-2xl border border-line bg-white shadow-[0_12px_40px_-24px_rgba(15,5,44,0.28)]";
  const esc = (v) => R.escapeHtml(v == null ? "" : String(v));
  let loading = true, error = null, info = null;

  function render() {
    if (loading) {
      root.innerHTML = `<section class="${card}">${R.loadingStateHtml("Memuat halaman penilaian...")}</section>`;
      return;
    }
    if (error) {
      if (error instanceof R.ApiError && error.status === 410) {
        root.innerHTML = `<section class="${card}">${R.emptyStateHtml("clock", "Tautan Penilaian Tidak Tersedia", R.errorMessage(error))}</section>`;
      } else {
        root.innerHTML = `<section class="${card} p-6">${R.errorStateHtml(error, 'data-rating-retry=""')}</section>`;
        R.hydrateIcons(root);
      }
      return;
    }
    if (!info) {
      root.innerHTML = `<section class="${card}">${R.emptyStateHtml("ticket", "Tiket tidak ditemukan", "Periksa kembali tautan penilaian yang Anda buka.")}</section>`;
      R.hydrateIcons(root);
      return;
    }
    root.innerHTML = `<section class="${card} overflow-hidden border-0 bg-white shadow-[0_24px_60px_-30px_rgba(25,15,46,0.35)]"><div class="bg-navy px-6 py-6 text-white sm:px-8"><p class="text-[11px] font-extrabold uppercase tracking-[0.2em] text-gold">Penilaian Pelayanan</p><h1 class="mt-1.5 text-2xl font-black tracking-tight sm:text-3xl">Bagaimana pengalaman pelayanan Anda?</h1><p class="mt-1 text-xs font-semibold text-slate-300">${esc(R.formatBranchDisplayName(info.branch_name))}</p></div><div class="space-y-6 p-6 sm:p-8"><div class="grid gap-3 rounded-2xl border border-line bg-slate-50/80 p-4 sm:grid-cols-3"><div><p class="text-[10px] font-extrabold uppercase tracking-wider text-muted">Nomor antrian</p><p class="mt-1 font-mono text-xl font-black text-brand">${esc(info.ticket_code)}</p></div><div><p class="text-[10px] font-extrabold uppercase tracking-wider text-muted">Layanan</p><p class="mt-1 text-sm font-extrabold text-ink">${esc(info.service_name)}</p></div><div><p class="text-[10px] font-extrabold uppercase tracking-wider text-muted">Petugas yang melayani</p><p class="mt-1 text-sm font-extrabold text-ink">${esc(info.staff_name || info.counter_name || "Petugas Counter")}</p></div></div>${R.alertHtml("info", "Penilaian pelayanan tersedia di Monitor-CS", "Terima kasih telah berkunjung ke Raja Emas Indonesia. Penilaian pelayanan saat ini dikelola melalui sistem Monitor-CS.")}</div></section>`;
    R.hydrateIcons(root);
  }

  async function load() {
    loading = true; error = null; render();
    try {
      info = await R.api.ticketRatingInfo(token);
    } catch (err) {
      info = null; error = err;
    } finally {
      loading = false; render();
    }
  }

  root.addEventListener("click", (event) => {
    if (event.target.closest("[data-rating-retry]")) void load();
  });
  load();
})();
