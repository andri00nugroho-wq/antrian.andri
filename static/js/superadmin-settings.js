(function () {
  "use strict";
  const R = window.REI;
  const C = window.REICommon;
  const SA = window.REISuperadmin;
  const esc = R.escapeHtml;

  function isExternalVideoUrl(value) {
    try {
      const parsed = new URL(value);
      const isLocal = parsed.hostname === "localhost" || parsed.hostname === "127.0.0.1" || parsed.hostname === "::1";
      return Boolean(
        parsed.hostname &&
        !parsed.username &&
        !parsed.password &&
        (parsed.protocol === "https:" || (parsed.protocol === "http:" && isLocal)),
      );
    } catch {
      return false;
    }
  }

  function mountSettings(container, ctx) {
    let destroyed = false;
    let data = null;
    let loading = true;
    let refreshing = false;
    let error = null;
    let req = 0;

    const wa = { branchId: "global", state: null, draft: {}, metaDraft: { ticket: "", called: "", reminder: "", completed: "" }, loading: true, saving: false, resetting: false, error: null, notice: null, req: 0 };
    const tv = { branchId: "global", state: null, enabled: false, url: "", title: "Informasi Raja Emas Indonesia", loading: true, saving: false, resetting: false, deleting: false, uploading: false, selectedFile: null, error: null, notice: null, req: 0 };
    const auto = { branchId: "global", state: null, reminderEnabled: true, reminderThreshold: "3", qrTtlSeconds: "300", sessionTtlSeconds: "600", loading: true, saving: false, resetting: false, error: null, notice: null, req: 0 };

    function branchesList() { return (data && data.branches) || []; }
    function scopeOptions() {
      return [{ value: "global", label: "Pusat (Berlaku Semua Cabang)" }].concat(branchesList().map((b) => ({ value: String(b.branch_id), label: `${R.formatBranchDisplayName(b.branch_name)} (${b.branch_code})` })));
    }
    function scopeBadge(state, branchId) {
      if (!state) return "";
      if (branchId === "global") return R.badgeHtml("info", "Standar Pusat");
      if (state.is_branch_override) return R.badgeHtml("gold", "Khusus Cabang Ini");
      return R.badgeHtml("success", "Mengikuti Pusat");
    }
    function resetLabel(branchId) { return branchId === "global" ? "Kembalikan ke Standar" : "Ikuti Standar Pusat"; }

    async function loadOverview(background) {
      const id = ++req;
      error = null;
      if (background && data) refreshing = true; else loading = true;
      render();
      try {
        const result = await R.api.superadminWaOverview();
        if (id !== req || destroyed) return;
        data = result;
      } catch (err) {
        if (id === req && !destroyed) error = err;
      } finally {
        if (id === req && !destroyed) { loading = false; refreshing = false; render(); }
      }
    }

    // ------- WA templates -------
    async function loadWa(target) {
      const id = ++wa.req;
      wa.loading = true; wa.error = null;
      render();
      try {
        const result = await R.api.superadminWaTemplates(target === "global" ? null : target);
        if (id !== wa.req || destroyed) return;
        wa.state = result;
        wa.draft = { ...(result.defaults || {}), ...(result.templates || {}) };
        wa.metaDraft = { ticket: "", called: "", reminder: "", completed: "", ...(result.meta_templates || {}) };
      } catch (err) {
        if (id === wa.req && !destroyed) wa.error = err;
      } finally {
        if (id === wa.req && !destroyed) { wa.loading = false; render(); }
      }
    }
    async function waSave() {
      wa.saving = true; wa.notice = null;
      render();
      try {
        const target = wa.branchId;
        const updated = await R.api.updateSuperadminWaTemplates({ branch_id: target === "global" ? null : target, templates: wa.draft, meta_templates: wa.metaDraft });
        if (destroyed) return;
        wa.state = updated;
        wa.draft = { ...(updated.defaults || {}), ...(updated.templates || {}) };
        wa.metaDraft = { ticket: "", called: "", reminder: "", completed: "", ...(updated.meta_templates || {}) };
        wa.notice = { tone: "success", message: target === "global" ? "Template pesan WhatsApp global berhasil disimpan." : "Template pesan WhatsApp cabang berhasil disimpan." };
      } catch (err) {
        if (!destroyed) wa.notice = { tone: "danger", message: R.errorMessage(err) };
      } finally {
        if (!destroyed) { wa.saving = false; render(); }
      }
    }
    async function waReset() {
      wa.resetting = true; wa.notice = null;
      render();
      try {
        const target = wa.branchId;
        const updated = await R.api.updateSuperadminWaTemplates({ branch_id: target === "global" ? null : target, reset_to_default: true });
        if (destroyed) return;
        wa.state = updated;
        wa.draft = { ...(updated.defaults || {}), ...(updated.templates || {}) };
        wa.metaDraft = { ticket: "", called: "", reminder: "", completed: "", ...(updated.meta_templates || {}) };
        wa.notice = { tone: "success", message: target === "global" ? "Template WhatsApp global dikembalikan ke bawaan sistem." : "Template cabang dikembalikan mengikuti default global." };
      } catch (err) {
        if (!destroyed) wa.notice = { tone: "danger", message: R.errorMessage(err) };
      } finally {
        if (!destroyed) { wa.resetting = false; render(); }
      }
    }
    function waHtml() {
      let html = `<div class="flex flex-wrap items-start justify-between gap-4 border-b border-line pb-4"><div class="flex items-start gap-3"><span class="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-gold-soft text-gold-dark">${R.icon("whatsapp", "", "lg")}</span><div><h2 class="text-base font-black text-ink">Pengaturan Template Pesan WhatsApp</h2><p class="mt-0.5 text-xs leading-relaxed text-muted">Atur format pesan WhatsApp untuk default seluruh cabang atau khusus cabang tertentu. Jangan hapus teks di dalam tanda { }.</p></div></div>${scopeBadge(wa.state, wa.branchId)}</div>`;
      html += `<div class="mt-4 flex flex-col gap-3 sm:flex-row sm:items-end sm:justify-between"><div class="w-full sm:max-w-sm">${C.field({ label: "Target Pengaturan Template", htmlFor: "superadmin-wa-template-scope", children: C.select({ id: "superadmin-wa-template-scope", value: wa.branchId, options: scopeOptions(), attrs: 'data-wa-scope=""' }) })}</div>${C.button({ type: "button", variant: "outline", loading: wa.resetting, disabled: wa.loading || wa.saving, label: resetLabel(wa.branchId), attrs: "data-wa-reset" })}</div>`;
      if (wa.notice) html += `<div class="mt-4">${C.alert(wa.notice.tone, esc(wa.notice.message))}</div>`;
      if (wa.loading) html += `<div class="mt-5">${C.loading("Memuat template pesan WhatsApp...")}</div>`;
      else if (wa.error) html += `<div class="mt-5">${C.errorState(wa.error, "data-wa-retry")}</div>`;
      else {
        html += `<form id="wa-tpl-form" class="mt-5 space-y-5"><div class="grid gap-4 xl:grid-cols-2">`;
        for (const item of SA.WA_TEMPLATE_FIELDS) {
          html += `<div class="rounded-2xl border border-line bg-slate-50/50 p-4">${C.field({ label: item.label, htmlFor: `superadmin-wa-tpl-${item.key}`, required: true, hint: item.description, children: C.textarea({ id: `superadmin-wa-tpl-${item.key}`, value: wa.draft[item.key] ?? "", rows: 4, required: true, attrs: `data-wa-tpl="${item.key}"` }) })}<div class="mt-3 flex flex-wrap gap-1.5">${item.variables.length ? item.variables.map((variable) => R.badgeHtml(undefined, esc(`{${variable}}`))).join("") : `<span class="text-[11px] font-semibold text-muted">Tanpa variabel</span>`}</div>`;
          if (item.key === "ticket" || item.key === "called") {
            html += `<div class="mt-3 border-t border-line/70 pt-3">${C.field({ label: "Nama Template Meta", htmlFor: `superadmin-wa-meta-${item.key}`, hint: "Opsional: isi nama template WhatsApp yang sudah disetujui (APPROVED).", children: C.input({ id: `superadmin-wa-meta-${item.key}`, value: wa.metaDraft[item.key] ?? "", placeholder: "Contoh: tiket_antrian_rei", maxLength: 120, attrs: `data-wa-meta="${item.key}"` }) })}</div>`;
          }
          html += `</div>`;
        }
        html += `</div><div class="flex justify-end">${C.button({ type: "submit", icon: "check", loading: wa.saving, disabled: wa.resetting, label: "Simpan Template Pesan", attrs: 'form="wa-tpl-form"' })}</div></form>`;
      }
      return C.card(html, "p-5 sm:p-6");
    }

    // ------- TV video -------
    function tvPreviewHtml() {
      const youtubeVideoId = SA.getYouTubeVideoId(tv.url);
      const hasUploadedVideo = /^\/api\/media\//.test(tv.url);
      if (youtubeVideoId) return `<div class="overflow-hidden rounded-2xl border border-line bg-navy"><iframe src="${SA.youtubeEmbedUrl(youtubeVideoId)}" title="Pratinjau video TV" allow="autoplay; encrypted-media; picture-in-picture" referrerpolicy="strict-origin-when-cross-origin" loading="lazy" class="aspect-video max-h-72 w-full bg-navy"></iframe></div>`;
      if (hasUploadedVideo) return `<div class="overflow-hidden rounded-2xl border border-line bg-navy"><video src="${esc(R.mediaUrl(tv.url))}" controls preload="metadata" class="aspect-video max-h-72 w-full bg-navy object-contain" aria-label="Pratinjau video TV"></video></div>`;
      return "";
    }
    function updateTvPreview() {
      const host = container.querySelector("[data-tv-preview]");
      if (host) { host.innerHTML = tvPreviewHtml(); R.hydrateIcons(host); }
    }
    async function loadTv(target) {
      const id = ++tv.req;
      tv.loading = true; tv.error = null;
      render();
      try {
        const result = await R.api.superadminTvVideo(target === "global" ? null : target);
        if (id !== tv.req || destroyed) return;
        tv.state = result;
        tv.enabled = Boolean(result.enabled);
        tv.url = result.url || "";
        tv.title = result.title || "Informasi Raja Emas Indonesia";
      } catch (err) {
        if (id === tv.req && !destroyed) tv.error = err;
      } finally {
        if (id === tv.req && !destroyed) { tv.loading = false; render(); }
      }
    }
    function applyTvUpdated(updated) {
      tv.state = updated;
      tv.enabled = Boolean(updated.enabled);
      tv.url = updated.url || "";
      tv.title = updated.title || "Informasi Raja Emas Indonesia";
    }
    async function tvUpload() {
      if (!tv.selectedFile) return;
      tv.uploading = true; tv.notice = null;
      render();
      try {
        const uploaded = await R.api.uploadSuperadminMedia(tv.selectedFile);
        if (destroyed) return;
        tv.url = uploaded.url;
        tv.enabled = true;
        tv.selectedFile = null;
        tv.notice = { tone: "success", message: "Video berhasil diunggah. Optimasi berjalan di latar belakang; simpan sekarang, TV beralih otomatis setelah siap." };
      } catch (err) {
        if (!destroyed) tv.notice = { tone: "danger", message: R.errorMessage(err) };
      } finally {
        if (!destroyed) { tv.uploading = false; render(); }
      }
    }
    async function tvSave() {
      const cleanUrl = tv.url.trim();
      if (tv.enabled && !SA.getYouTubeVideoId(cleanUrl) && !/^\/api\/media\/[a-f0-9]{32}\.(?:mp4|webm)$/.test(cleanUrl) && !isExternalVideoUrl(cleanUrl)) {
        tv.notice = { tone: "danger", message: "Masukkan URL video HTTPS yang valid, URL YouTube, atau unggah video MP4/WebM." };
        render();
        return;
      }
      tv.saving = true; tv.notice = null;
      render();
      try {
        const target = tv.branchId;
        const updated = await R.api.updateSuperadminTvVideo({ branch_id: target === "global" ? null : target, enabled: tv.enabled, url: cleanUrl, title: tv.title.trim() || "Informasi Raja Emas Indonesia" });
        if (destroyed) return;
        applyTvUpdated(updated);
        tv.notice = { tone: "success", message: target === "global" ? "Tautan video TV global berhasil disimpan." : "Tautan video TV cabang berhasil disimpan." };
      } catch (err) {
        if (!destroyed) tv.notice = { tone: "danger", message: R.errorMessage(err) };
      } finally {
        if (!destroyed) { tv.saving = false; render(); }
      }
    }
    async function tvReset() {
      tv.resetting = true; tv.notice = null;
      render();
      try {
        const target = tv.branchId;
        const updated = await R.api.updateSuperadminTvVideo({ branch_id: target === "global" ? null : target, reset_to_default: true });
        if (destroyed) return;
        applyTvUpdated(updated);
        tv.notice = { tone: "success", message: target === "global" ? "Video TV global dinonaktifkan dan dikembalikan ke default." : "Video TV cabang dikembalikan mengikuti default global." };
      } catch (err) {
        if (!destroyed) tv.notice = { tone: "danger", message: R.errorMessage(err) };
      } finally {
        if (!destroyed) { tv.resetting = false; render(); }
      }
    }
    async function tvDelete() {
      tv.deleting = true; tv.notice = null;
      render();
      try {
        const target = tv.branchId;
        const updated = await R.api.updateSuperadminTvVideo({ branch_id: target === "global" ? null : target, enabled: false, url: "", title: "Informasi Raja Emas Indonesia" });
        if (destroyed) return;
        applyTvUpdated(updated);
        tv.notice = { tone: "success", message: target === "global" ? "Video TV global berhasil dihapus dan tidak lagi ditampilkan di TV." : "Video TV cabang berhasil dihapus dan tidak lagi ditampilkan di TV." };
      } catch (err) {
        if (!destroyed) tv.notice = { tone: "danger", message: R.errorMessage(err) };
      } finally {
        if (!destroyed) { tv.deleting = false; render(); }
      }
    }
    function tvHtml() {
      const hasVideoSource = Boolean(tv.url.trim());
      let html = `<div class="flex flex-wrap items-start justify-between gap-4 border-b border-line pb-4"><div class="flex items-start gap-3"><span class="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-purple-50 text-purple-700">${R.icon("play", "", "lg")}</span><div><h2 class="text-base font-black text-ink">Pengaturan Video TV</h2><p class="mt-0.5 text-xs leading-relaxed text-muted">Masukkan tautan YouTube atau unggah video MP4/WebM untuk diputar di layar TV cabang.</p></div></div>${scopeBadge(tv.state, tv.branchId)}</div>`;
      html += `<div class="mt-4 flex flex-col gap-3 sm:flex-row sm:items-end sm:justify-between"><div class="w-full sm:max-w-sm">${C.field({ label: "Target Pengaturan Video TV", htmlFor: "superadmin-tv-video-scope", children: C.select({ id: "superadmin-tv-video-scope", value: tv.branchId, options: scopeOptions(), disabled: tv.uploading, attrs: 'data-tv-scope=""' }) })}</div>${C.button({ type: "button", variant: "outline", loading: tv.resetting, disabled: tv.loading || tv.saving || tv.deleting || tv.uploading, label: resetLabel(tv.branchId), attrs: "data-tv-reset" })}</div>`;
      if (tv.notice) html += `<div class="mt-4">${C.alert(tv.notice.tone, esc(tv.notice.message))}</div>`;
      if (tv.loading) html += `<div class="mt-5">${C.loading("Memuat pengaturan video TV...")}</div>`;
      else if (tv.error) html += `<div class="mt-5">${C.errorState(tv.error, "data-tv-retry")}</div>`;
      else {
        html += `<form id="tv-video-form" class="mt-5 space-y-5">`;
        html += `<label class="flex items-start gap-3 rounded-xl border border-line bg-slate-50/70 p-4"><input id="superadmin-tv-video-enabled" type="checkbox"${tv.enabled ? " checked" : ""}${tv.uploading ? " disabled" : ""} class="mt-0.5 h-4 w-4 rounded border-line text-brand focus:ring-brand"><span><span class="block text-sm font-extrabold text-ink">Tampilkan video di TV</span><span class="mt-0.5 block text-xs text-muted">Video diputar berulang pada layar TV.</span></span></label>`;
        html += `<div class="space-y-2">${C.field({ label: "URL video (Upload, YouTube, atau URL MP4/WebM HTTPS)", hint: "Bisa diisi link video eksternal (https://...) sebagai Plan B tanpa upload.", htmlFor: "superadmin-tv-video-url", required: tv.enabled, children: C.input({ id: "superadmin-tv-video-url", value: tv.url, placeholder: "https://www.youtube.com/watch?v=...", maxLength: 2048, required: tv.enabled, disabled: tv.uploading, attrs: 'data-tv-url data-paint-focus="tv-url"' }) })}<p class="text-xs leading-relaxed text-muted">Tempel tautan YouTube, atau unggah video MP4/WebM. Setelah upload selesai, klik Simpan Video TV.</p><div class="flex flex-wrap items-end gap-3">${C.field({ label: "Pilih file video", htmlFor: "superadmin-tv-video-file", children: C.input({ id: "superadmin-tv-video-file", type: "file", accept: "video/mp4,video/webm,.mp4,.webm", disabled: tv.uploading || tv.saving || tv.resetting || tv.deleting, attrs: "data-tv-file" }) })}${C.button({ type: "button", variant: "outline", loading: tv.uploading, disabled: !tv.selectedFile || tv.saving || tv.resetting || tv.deleting, label: "Unggah Video", attrs: "data-tv-upload" })}</div>${tv.selectedFile ? `<p class="text-xs text-muted">File dipilih: ${esc(tv.selectedFile.name)}</p>` : ""}${hasVideoSource ? C.button({ type: "button", variant: "outline", loading: tv.deleting, disabled: tv.saving || tv.resetting || tv.deleting || tv.uploading, className: "border-red-300 text-red-700 hover:bg-red-50", label: tv.deleting ? "Menghapus" : "Hapus video", attrs: "data-tv-delete" }) : ""}</div>`;
        html += C.field({ label: "Judul video", htmlFor: "superadmin-tv-video-title", required: true, children: C.input({ id: "superadmin-tv-video-title", value: tv.title, placeholder: "Informasi Raja Emas Indonesia", maxLength: 120, required: true, disabled: tv.uploading, attrs: "data-tv-title" }) });
        html += `<div data-tv-preview="">${tvPreviewHtml()}</div>`;
        html += `<div class="flex justify-end">${C.button({ type: "submit", icon: "check", loading: tv.saving, disabled: tv.resetting || tv.deleting || tv.uploading, label: "Simpan Video TV", attrs: 'form="tv-video-form"' })}</div></form>`;
      }
      return C.card(html, "p-5 sm:p-6");
    }

    // ------- Queue automation -------
    async function loadAuto(target) {
      const id = ++auto.req;
      auto.loading = true; auto.error = null;
      render();
      try {
        const result = await R.api.superadminQueueAutomation(target === "global" ? null : target);
        if (id !== auto.req || destroyed) return;
        auto.state = result;
        auto.reminderEnabled = Boolean(result.reminder_enabled);
        auto.reminderThreshold = String(result.reminder_threshold);
        auto.qrTtlSeconds = String(result.qr_ttl_seconds);
        auto.sessionTtlSeconds = String(result.session_ttl_seconds);
      } catch (err) {
        if (id === auto.req && !destroyed) auto.error = err;
      } finally {
        if (id === auto.req && !destroyed) { auto.loading = false; render(); }
      }
    }
    function applyAutoUpdated(updated) {
      auto.state = updated;
      auto.reminderEnabled = Boolean(updated.reminder_enabled);
      auto.reminderThreshold = String(updated.reminder_threshold);
      auto.qrTtlSeconds = String(updated.qr_ttl_seconds);
      auto.sessionTtlSeconds = String(updated.session_ttl_seconds);
    }
    async function autoSave() {
      const threshold = Number(auto.reminderThreshold);
      const qrTtl = Number(auto.qrTtlSeconds);
      const sessionTtl = Number(auto.sessionTtlSeconds);
      if (!Number.isInteger(threshold) || threshold < 1 || threshold > 20) {
        auto.notice = { tone: "danger", message: "Ambang pengingat harus berupa angka bulat 1-20." };
        render();
        return;
      }
      if (!Number.isInteger(qrTtl) || qrTtl < 30 || qrTtl > 3600) {
        auto.notice = { tone: "danger", message: "Masa berlaku QR harus berupa angka bulat 30-3.600 detik." };
        render();
        return;
      }
      if (!Number.isInteger(sessionTtl) || sessionTtl < 60 || sessionTtl > 3600) {
        auto.notice = { tone: "danger", message: "Masa berlaku sesi harus berupa angka bulat 60-3.600 detik." };
        render();
        return;
      }
      auto.saving = true; auto.notice = null;
      render();
      try {
        const target = auto.branchId;
        const updated = await R.api.updateSuperadminQueueAutomation({ branch_id: target === "global" ? null : target, reminder_enabled: auto.reminderEnabled, reminder_threshold: threshold, qr_ttl_seconds: qrTtl, session_ttl_seconds: sessionTtl });
        if (destroyed) return;
        applyAutoUpdated(updated);
        auto.notice = { tone: "success", message: target === "global" ? "Pengaturan otomasi & masa berlaku QR/sesi global berhasil disimpan." : "Pengaturan otomasi & masa berlaku QR/sesi cabang berhasil disimpan." };
      } catch (err) {
        if (!destroyed) auto.notice = { tone: "danger", message: R.errorMessage(err) };
      } finally {
        if (!destroyed) { auto.saving = false; render(); }
      }
    }
    async function autoReset() {
      auto.resetting = true; auto.notice = null;
      render();
      try {
        const target = auto.branchId;
        const updated = await R.api.updateSuperadminQueueAutomation({ branch_id: target === "global" ? null : target, reset_to_default: true });
        if (destroyed) return;
        applyAutoUpdated(updated);
        auto.notice = { tone: "success", message: target === "global" ? "Pengaturan otomasi global dikembalikan ke bawaan sistem." : "Pengaturan otomasi cabang dikembalikan mengikuti default global." };
      } catch (err) {
        if (!destroyed) auto.notice = { tone: "danger", message: R.errorMessage(err) };
      } finally {
        if (!destroyed) { auto.resetting = false; render(); }
      }
    }
    function autoHtml() {
      let html = `<div class="flex flex-wrap items-start justify-between gap-4 border-b border-line pb-4"><div class="flex items-start gap-3"><span class="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-blue-50 text-blue-600">${R.icon("clock", "", "lg")}</span><div><h2 class="text-base font-black text-ink">Otomasi Pengingat &amp; Masa Berlaku Sesi</h2><p class="mt-0.5 text-xs leading-relaxed text-muted">Atur pengingat WhatsApp, ambang pengingat antrian, dan batas waktu sesi untuk seluruh cabang atau cabang tertentu.</p></div></div>${scopeBadge(auto.state, auto.branchId)}</div>`;
      html += `<div class="mt-4 flex flex-col gap-3 sm:flex-row sm:items-end sm:justify-between"><div class="w-full sm:max-w-sm">${C.field({ label: "Target Pengaturan Otomasi", htmlFor: "superadmin-automation-scope", children: C.select({ id: "superadmin-automation-scope", value: auto.branchId, options: scopeOptions(), attrs: 'data-auto-scope=""' }) })}</div>${C.button({ type: "button", variant: "outline", loading: auto.resetting, disabled: auto.loading || auto.saving, label: resetLabel(auto.branchId), attrs: "data-auto-reset" })}</div>`;
      if (auto.notice) html += `<div class="mt-4">${C.alert(auto.notice.tone, esc(auto.notice.message))}</div>`;
      if (auto.loading) html += `<div class="mt-5">${C.loading("Memuat pengaturan otomasi...")}</div>`;
      else if (auto.error) html += `<div class="mt-5">${C.errorState(auto.error, "data-auto-retry")}</div>`;
      else {
        html += `<form id="auto-form" class="mt-5 space-y-5">`;
        html += `<label class="flex items-start gap-3 rounded-xl border border-line bg-slate-50/70 p-4"><input id="superadmin-reminder-enabled" type="checkbox"${auto.reminderEnabled ? " checked" : ""} class="mt-0.5 h-4 w-4 rounded border-line text-brand focus:ring-brand"><span><span class="block text-sm font-extrabold text-ink">Aktifkan pengingat WhatsApp</span><span class="mt-0.5 block text-xs text-muted">Kirim pengingat otomatis ketika posisi antrian mencapai ambang yang ditentukan.</span></span></label>`;
        html += `<div class="grid gap-4 sm:grid-cols-2">${C.field({ label: "Ambang pengingat", htmlFor: "superadmin-reminder-threshold", required: true, hint: "1-20 antrian sebelum dipanggil.", children: C.input({ id: "superadmin-reminder-threshold", type: "number", min: 1, max: 20, step: 1, value: auto.reminderThreshold, required: true, attrs: "data-auto-threshold" }) })}${C.field({ label: "Masa berlaku sesi", htmlFor: "superadmin-session-ttl", required: true, hint: "60-3.600 detik.", children: C.input({ id: "superadmin-session-ttl", type: "number", min: 60, max: 3600, step: 1, value: auto.sessionTtlSeconds, required: true, attrs: "data-auto-session" }) })}</div>`;
        html += `<div class="flex justify-end">${C.button({ type: "submit", icon: "check", loading: auto.saving, disabled: auto.resetting, label: "Simpan Otomasi", attrs: 'form="auto-form"' })}</div></form>`;
      }
      return C.card(html, "p-5 sm:p-6");
    }

    function render() {
      if (destroyed) return;
      let html = `<div class="space-y-6">${C.pageHeader({ eyebrow: "Pengaturan Pusat", title: "Pengaturan & Pantauan WhatsApp", description: "Kelola template pesan WhatsApp, video TV, otomasi antrian, dan pantau penggunaan layanan WhatsApp di seluruh cabang.", actions: SA.refreshButton(refreshing) })}`;
      if (loading && !data) {
        html += C.card(C.loading("Memuat status dan statistik WhatsApp..."));
      } else if (error && !data) {
        html += C.card(C.errorState(error, "data-settings-retry"), "p-6");
      } else if (data) {
        html += waHtml();
        html += tvHtml();
        html += autoHtml();
        const stats = [
          { label: "Tiket via WhatsApp", value: data.total_wa_tickets, detail: `${data.total_wa_sessions} sesi QR tercatat`, icon: "whatsapp", tone: "brand" },
          { label: "Pesan Keluar Terkirim", value: data.outbound_sent, detail: `Dari total ${data.total_outbound} pesan keluar`, icon: "checkDouble", tone: "blue" },
          { label: "Pesan Menunggu Kirim", value: data.outbound_pending, detail: "Sedang dalam antrean kirim", icon: "clock", tone: "gold" },
          { label: "Pesan Masuk / Gagal", value: data.total_inbound, detail: `${data.outbound_failed} pesan keluar gagal`, icon: "bell", tone: "navy" },
        ];
        html += `<div class="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">${stats.map((s) => C.statCard(s)).join("")}</div>`;
        const byKind = data.by_kind || [];
        if (byKind.length) {
          html += C.card(`<h2 class="font-black text-ink">Rincian Penggunaan per Jenis Pesan</h2><p class="mt-0.5 text-xs text-muted">Distribusi pesan keluar berdasarkan kategori notifikasi.</p><div class="mt-4 grid gap-3 sm:grid-cols-2 lg:grid-cols-3">${byKind.map((item) => `<div class="flex items-center justify-between rounded-xl border border-line bg-slate-50/60 px-4 py-3"><div><p class="font-mono text-xs font-black uppercase text-ink">${esc(item.kind)}</p><p class="mt-0.5 text-[11px] font-semibold text-muted">Terkirim: ${esc(String(item.sent))} \u00b7 Gagal: ${esc(String(item.failed))}</p></div><span class="rounded-lg bg-brand-soft px-2.5 py-1 text-sm font-black text-brand">${esc(String(item.total))}</span></div>`).join("")}</div>`, "p-5 sm:p-6");
        }
      }
      html += `</div>`;
      SA.paint(container, html);
    }

    container.addEventListener("click", (event) => {
      if (event.target.closest("[data-sa-refresh]")) { void loadOverview(true); return; }
      if (event.target.closest("[data-settings-retry]")) { void loadOverview(false); return; }
      if (event.target.closest("[data-wa-reset]")) { if (!wa.resetting && !wa.loading && !wa.saving) void waReset(); return; }
      if (event.target.closest("[data-wa-retry]")) { void loadWa(wa.branchId); return; }
      if (event.target.closest("[data-tv-reset]")) { if (!tv.resetting && !tv.loading && !tv.saving && !tv.deleting && !tv.uploading) void tvReset(); return; }
      if (event.target.closest("[data-tv-retry]")) { void loadTv(tv.branchId); return; }
      if (event.target.closest("[data-tv-upload]")) {
        const btn = event.target.closest("[data-tv-upload]");
        if (!btn.disabled) void tvUpload();
        return;
      }
      if (event.target.closest("[data-tv-delete]")) {
        const btn = event.target.closest("[data-tv-delete]");
        if (!btn.disabled) void tvDelete();
        return;
      }
      if (event.target.closest("[data-auto-reset]")) { if (!auto.resetting && !auto.loading && !auto.saving) void autoReset(); return; }
      if (event.target.closest("[data-auto-retry]")) { void loadAuto(auto.branchId); }
    });
    container.addEventListener("change", (event) => {
      const t = event.target;
      if (!t || !t.id) {
        if (t && t.hasAttribute && t.hasAttribute("data-tv-file")) {
          tv.selectedFile = (t.files && t.files[0]) || null;
          t.value = "";
          render();
        }
        return;
      }
      if (t.id === "superadmin-wa-template-scope") { wa.notice = null; wa.branchId = t.value; void loadWa(t.value); return; }
      if (t.id === "superadmin-tv-video-scope") { tv.notice = null; tv.branchId = t.value; void loadTv(t.value); return; }
      if (t.id === "superadmin-automation-scope") { auto.notice = null; auto.branchId = t.value; void loadAuto(t.value); return; }
      if (t.id === "superadmin-tv-video-enabled") { tv.enabled = t.checked; return; }
      if (t.id === "superadmin-tv-video-file") {
        tv.selectedFile = (t.files && t.files[0]) || null;
        t.value = "";
        render();
        return;
      }
      if (t.id === "superadmin-reminder-enabled") { auto.reminderEnabled = t.checked; }
    });
    container.addEventListener("input", (event) => {
      const t = event.target;
      if (!t || !t.id) return;
      const id = t.id;
      if (id.startsWith("superadmin-wa-tpl-")) { wa.draft[id.slice("superadmin-wa-tpl-".length)] = t.value; return; }
      if (id.startsWith("superadmin-wa-meta-")) { wa.metaDraft[id.slice("superadmin-wa-meta-".length)] = t.value; return; }
      if (id === "superadmin-tv-video-url") { tv.url = t.value; updateTvPreview(); return; }
      if (id === "superadmin-tv-video-title") { tv.title = t.value; return; }
      if (id === "superadmin-reminder-threshold") { auto.reminderThreshold = t.value; return; }
      if (id === "superadmin-session-ttl") { auto.sessionTtlSeconds = t.value; }
    });
    container.addEventListener("submit", (event) => {
      const form = event.target;
      if (!form || !form.id) return;
      if (form.id === "wa-tpl-form") { event.preventDefault(); void waSave(); }
      else if (form.id === "tv-video-form") { event.preventDefault(); void tvSave(); }
      else if (form.id === "auto-form") { event.preventDefault(); void autoSave(); }
    });
    render();
    void loadOverview(false);
    void loadWa("global");
    void loadTv("global");
    void loadAuto("global");
    return {
      destroy() {
        destroyed = true; req++; wa.req++; tv.req++; auto.req++;
      },
    };
  }
  SA.register("pengaturan", mountSettings);
})();
