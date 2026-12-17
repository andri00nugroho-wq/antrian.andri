(function () {
  "use strict";
  const R = window.REI;
  const C = window.REICommon;
  const esc = R.escapeHtml;

  const ROUTES = {
    ringkasan: "/superadmin",
    harga: "/superadmin/harga",
    cabang: "/superadmin/cabang",
    counter: "/superadmin/counter",
    layanan: "/superadmin/layanan",
    pengguna: "/superadmin/pengguna",
    antrian: "/superadmin/antrian",
    aktivitas: "/superadmin/aktivitas",
    webhooks: "/superadmin/webhooks",
    pelanggan: "/superadmin/pelanggan",
    crm_customers: "/superadmin/crm-customers",
    api_customer: "/superadmin/api",
    pengaturan: "/superadmin/pengaturan",
  };
  const NAV = [
    { id: "ringkasan", href: ROUTES.ringkasan, label: "Ringkasan", icon: "chart" },
    { id: "harga", href: ROUTES.harga, label: "Harga Emas", icon: "goldBar" },
    { id: "cabang", href: ROUTES.cabang, label: "Cabang", icon: "building" },
    { id: "counter", href: ROUTES.counter, label: "Counter", icon: "desktop" },
    { id: "layanan", href: ROUTES.layanan, label: "Layanan", icon: "route" },
    { id: "pengguna", href: ROUTES.pengguna, label: "Pengguna", icon: "users" },
    { id: "antrian", href: ROUTES.antrian, label: "Antrian", icon: "ticket" },
    { id: "aktivitas", href: ROUTES.aktivitas, label: "Log Aktivitas", icon: "clockRotate" },
    { id: "webhooks", href: ROUTES.webhooks, label: "Status Kirim WA", icon: "clockRotate" },
    { id: "pelanggan", href: ROUTES.pelanggan, label: "Pelanggan Kiosk", icon: "users" },
    { id: "crm_customers", href: ROUTES.crm_customers, label: "Customer CRM", icon: "users" },
    { id: "api_customer", href: ROUTES.api_customer, label: "Integrasi Data", icon: "lock" },
    { id: "pengaturan", href: ROUTES.pengaturan, label: "Pengaturan", icon: "gear" },
  ];
  const WA_TEMPLATE_FIELDS = [
    { key: "ticket", label: "Tiket diterbitkan", description: "Berisi nomor antrian, nama customer, no HP, jenis transaksi, dan link live tracking.", variables: ["nomor_antrian", "nama", "hp", "layanan", "link"] },
    { key: "called", label: "Nomor dipanggil", description: "Menginformasikan nomor antrian dan counter tujuan.", variables: ["nomor_antrian", "loket"] },
  ];
  const GOLD_REGIONS = [
    { value: "jawa", label: "Jawa" },
    { value: "bali-sumatera-lombok-bangka", label: "Bali, Sumatera, Lombok, Bangka" },
    { value: "kalimantan-sulawesi-indonesia-timur", label: "Kalimantan, Sulawesi, Indonesia Timur" },
    { value: "batam", label: "Batam" },
  ];
  const BUYBACK_REGIONS = [
    { value: "jawa", label: "Jawa" },
    { value: "sumatera-bali", label: "Sumatera, Bali" },
    { value: "kalimantan-sulawesi-lombok", label: "Kalimantan, Sulawesi, Lombok" },
    { value: "batam", label: "Batam" },
  ];
  const LIST_PAGE_SIZE = 50;
  const TICKET_STATUS_OPTIONS = C.TICKET_STATUS_OPTIONS;
  const STANDARD_SERVICE_OPTIONS = [
    { value: "A", label: "A — JUAL" },
    { value: "B", label: "B — CEK BARANG" },
    { value: "C", label: "C — BELI" },
    { value: "D", label: "D — TANYA HARGA" },
  ];

  function paint(el, html) {
    const active = document.activeElement;
    let focusId = null, focusPaint = null, selStart = null, selEnd = null;
    if (active && el.contains(active)) {
      if (active.id) focusId = active.id;
      focusPaint = active.getAttribute("data-paint-focus");
      try { selStart = active.selectionStart; selEnd = active.selectionEnd; } catch {}
    }
    el.innerHTML = html;
    R.hydrateIcons(el);
    let target = null;
    if (focusPaint) target = el.querySelector(`[data-paint-focus="${focusPaint}"]`);
    if (!target && focusId) { try { target = el.querySelector(`#${CSS.escape(focusId)}`); } catch {} }
    if (target && typeof target.focus === "function") {
      target.focus();
      if (selStart !== null && selStart !== undefined) { try { target.setSelectionRange(selStart, selEnd); } catch {} }
    }
  }

  function roleBadge(role) {
    if (role === "superadmin") return R.badgeHtml("gold", `${R.icon("shield")} SUPERADMIN`);
    if (role === "admin") return R.badgeHtml("info", `${R.icon("userShield")} Admin cabang`);
    if (!role) return R.badgeHtml("neutral", `${R.icon("server")} Sistem / pelanggan`);
    return R.badgeHtml("neutral", `${R.icon("user")} Staff`);
  }
  function regionLabel(value, options) {
    const found = (options || []).find((item) => item.value === value);
    return found ? found.label : (value || "-");
  }
  function detail(label, value) {
    return `<div class="flex items-start justify-between gap-5 py-3 first:pt-0 last:pb-0"><dt class="shrink-0 text-muted">${esc(label)}</dt><dd class="text-right font-extrabold text-ink">${value}</dd></div>`;
  }
  function listPagination(o) {
    if (!o.total) return "";
    const limit = o.limit || LIST_PAGE_SIZE;
    const pageCount = Math.max(1, Math.ceil(o.total / limit));
    const page = Math.floor(o.offset / limit) + 1;
    const first = o.offset + 1;
    const last = Math.min(o.offset + limit, o.total);
    return `<nav aria-label="${esc(o.label)}" class="flex flex-col gap-3 border-t border-line px-4 py-4 sm:flex-row sm:items-center sm:justify-between"><p class="text-xs font-semibold text-muted" role="status" aria-live="polite">Menampilkan ${first}\u2013${last} dari ${o.total} ${esc(o.noun)}</p><div class="flex items-center justify-between gap-2 sm:justify-end">${C.button({ variant: "outline", size: "sm", icon: "arrowLeft", label: "Sebelumnya", disabled: !!o.loading || o.offset === 0, attrs: "data-sa-page-prev" })}<span class="min-w-28 text-center text-xs font-extrabold text-muted" aria-label="Halaman ${page} dari ${pageCount}">Halaman ${page} / ${pageCount}</span>${C.button({ variant: "outline", size: "sm", icon: "arrowRight", label: "Berikutnya", disabled: !!o.loading || o.offset + limit >= o.total, attrs: "data-sa-page-next" })}</div></nav>`;
  }
  function activityTimelineItem(a) {
    const branch = a.branch && a.branch.name ? a.branch.name : "Kantor Pusat";
    return `<li class="relative pb-5 last:pb-0"><span class="absolute -left-[29px] top-0 flex h-5 w-5 items-center justify-center rounded-full border-2 border-white bg-brand text-[8px] text-white">${R.icon("check")}</span><div class="rounded-xl border border-line bg-slate-50/70 p-4"><div class="flex flex-wrap items-start justify-between gap-2"><span class="inline-flex items-center gap-1.5 rounded-full px-2.5 py-1 text-[11px] font-extrabold font-mono tracking-tight ${R.TONES.info}">${esc(a.action)}</span><time datetime="${esc(a.created_at)}" class="text-[11px] font-bold text-muted">${esc(R.formatDateTime(a.created_at))}</time></div><p class="mt-3 text-sm font-bold leading-relaxed text-ink">${esc(a.summary)}</p><div class="mt-3 flex flex-wrap items-center gap-x-4 gap-y-2 text-[11px] font-semibold text-muted"><span class="inline-flex items-center gap-1.5">${R.icon("user")}${esc(a.actor_name || "-")}</span>${a.actor_email ? `<span class="inline-flex items-center gap-1.5">${R.icon("email")}${esc(a.actor_email)}</span>` : ""}<span class="inline-flex items-center gap-1.5">${R.icon("building")}${esc(branch)}</span>${roleBadge(a.actor_role)}</div></div></li>`;
  }
  function maskedWebhookPhone(phone) {
    if (!phone) return "-";
    return `${"*".repeat(Math.max(0, phone.length - 4))}${phone.slice(-4)}`;
  }
  function refreshButton(loading) {
    return C.button({ variant: "outline", icon: "refresh", loading: !!loading, label: "Segarkan", attrs: "data-sa-refresh" });
  }
  function getYouTubeVideoId(value) {
    const raw = String(value || "").trim();
    if (!raw) return null;
    if (/^[a-zA-Z0-9_-]{11}$/.test(raw)) return raw;
    try {
      const url = new URL(raw);
      const host = url.hostname.toLowerCase();
      const hosts = new Set(["youtube.com", "www.youtube.com", "m.youtube.com", "music.youtube.com", "youtube-nocookie.com", "www.youtube-nocookie.com", "youtu.be", "www.youtu.be"]);
      if (!hosts.has(host)) return null;
      if (host === "youtu.be" || host === "www.youtu.be") {
        const id = url.pathname.split("/").filter(Boolean)[0];
        return id && /^[a-zA-Z0-9_-]{11}$/.test(id) ? id : null;
      }
      const v = url.searchParams.get("v");
      if (v && /^[a-zA-Z0-9_-]{11}$/.test(v)) return v;
      const parts = url.pathname.split("/").filter(Boolean);
      if ((parts[0] === "embed" || parts[0] === "shorts" || parts[0] === "live") && parts[1] && /^[a-zA-Z0-9_-]{11}$/.test(parts[1])) return parts[1];
    } catch {}
    return null;
  }
  function youtubeEmbedUrl(id) {
    return `https://www.youtube-nocookie.com/embed/${id}?rel=0&controls=1`;
  }

  const SA = {
    ROUTES, NAV, WA_TEMPLATE_FIELDS, GOLD_REGIONS, BUYBACK_REGIONS, LIST_PAGE_SIZE, TICKET_STATUS_OPTIONS, STANDARD_SERVICE_OPTIONS,
    sections: {},
    register(id, fn) { SA.sections[id] = fn; },
    paint, roleBadge, regionLabel, detail, listPagination, activityTimelineItem, maskedWebhookPhone, refreshButton,
    getYouTubeVideoId, youtubeEmbedUrl,
  };
  window.REISuperadmin = SA;

  const root = document.querySelector("[data-superadmin-root]");
  if (!root) return;
  let session = null;
  let currentSectionId = null;
  let currentMount = null;
  let modalHost = null;
  let modal = null;

  function ensureModal() {
    if (!modalHost) {
      modalHost = document.createElement("div");
      modalHost.setAttribute("data-superadmin-modal-host", "");
      document.body.appendChild(modalHost);
      modal = new C.ModalManager(modalHost);
    }
    return modal;
  }

  function navLinkHtml(item, active) {
    const linkCls = active
      ? "bg-[#371f76] text-white shadow-[0_10px_22px_-12px_rgba(55,31,118,0.75)]"
      : "text-[#525252] hover:bg-[#f6f6ff] hover:text-[#371f76]";
    return `<a href="${item.href}" class="flex items-center gap-3 rounded-xl px-3 py-2.5 text-sm font-extrabold transition ${linkCls}"><span class="${active ? "text-[#f5bd24]" : "text-[#737373]"}">${R.icon(item.icon, "w-5")}</span><span>${esc(item.label)}</span>${active ? `<span class="ml-auto text-white/70">${R.icon("chevronRight", "w-3.5")}</span>` : ""}</a>`;
  }

  function renderShell() {
    const pathname = window.location.pathname;
    const sectionId = Object.keys(ROUTES).find((key) => ROUTES[key] === pathname) || "ringkasan";
    currentSectionId = sectionId;
    const current = NAV.find((item) => item.id === sectionId) || NAV[0];
    const navLinks = NAV.map((item) => navLinkHtml(item, item.id === sectionId)).join("");
    const mobileLinks = NAV.map((item) => {
      const active = item.id === sectionId;
      return `<a href="${item.href}" class="flex flex-col items-center gap-2 rounded-xl border px-3 py-3 text-xs font-extrabold transition ${active ? "border-brand bg-brand-soft text-brand-dark" : "border-line text-muted hover:bg-slate-50"}">${R.icon(item.icon)}<span>${esc(item.label)}</span></a>`;
    }).join("");
    const html = `<div class="relative min-h-dvh overflow-x-hidden bg-[#f6f6ff] text-[#0f052c]">${C.kioskBackground()}<a href="#superadmin-content" class="skip-link">Lewati ke konten</a><aside class="fixed inset-y-0 left-0 z-40 hidden w-72 flex-col border-r border-[#eceafe] bg-white/80 shadow-[0_24px_60px_-40px_rgba(55,31,118,0.5)] backdrop-blur-xl lg:flex"><div class="flex h-[76px] shrink-0 items-center gap-3 border-b border-[#eceafe] px-6">${C.brandMark("h-11 w-11 rounded-2xl shadow-sm")}<div><p class="text-xl font-black tracking-tight text-[#371f76]">Antrian REI</p><p class="mt-0.5 text-[10px] font-extrabold uppercase tracking-[0.2em] text-[#966e0e]">Superadmin</p></div></div><div class="px-4 pt-5"><div class="rounded-2xl border border-[#ecd79a] bg-gradient-to-br from-[#fffaf0] to-[#f8efd8] p-4"><p class="text-[10px] font-extrabold uppercase tracking-[0.16em] text-[#966e0e]">Pusat kendali</p><p class="mt-1.5 text-sm font-black text-[#371f76]">Satu jaringan, data terpisah.</p><p class="mt-1 text-[11px] leading-relaxed text-[#6b5a2a]">Kelola cabang dan akses tanpa mencampur antrian pelanggan.</p></div></div><nav class="mt-4 flex-1 space-y-1 overflow-y-auto px-3 pb-4" aria-label="Navigasi SUPERADMIN">${navLinks}</nav><div class="border-t border-[#eceafe] p-4"><div class="flex items-center gap-3 rounded-2xl border border-[#eceafe] bg-[#faf9ff] p-3"><span class="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-[#371f76]/10 text-[#371f76]">${R.icon("userShield", "", "lg")}</span><div class="min-w-0 flex-1"><p class="truncate text-xs font-black text-ink">${esc(session.name)}</p><p class="truncate text-[11px] text-muted">${esc(R.formatAccountSubtitle(session.email))}</p></div>${C.button({ variant: "ghost", size: "icon", icon: "logout", className: "shrink-0 text-[#371f76] hover:bg-[#eceafe]/70", attrs: 'data-superadmin-logout aria-label="Keluar dari akun"' })}</div></div></aside><div class="relative z-[1] flex min-h-dvh flex-col lg:pl-72"><header class="sticky top-0 z-30 flex h-16 items-center justify-between gap-3 border-b border-[#eceafe] bg-white/90 px-4 backdrop-blur-xl lg:hidden" data-superadmin-mobile-header>${C.brandMark("h-10 w-10 rounded-xl")}<div class="min-w-0 flex-1"><p class="text-[10px] font-extrabold uppercase tracking-[0.16em] text-[#966e0e]">Pusat kendali</p><p class="truncate text-sm font-black text-[#371f76]">${esc(current.label)}</p></div>${C.button({ variant: "ghost", size: "icon", icon: "logout", className: "text-[#371f76]", attrs: 'data-superadmin-logout aria-label="Keluar dari akun"' })}${C.button({ variant: "outline", size: "icon", icon: "bars", className: "", attrs: 'data-superadmin-mobile-toggle aria-expanded="false" aria-controls="superadmin-mobile-nav" aria-label="Buka menu"' })}</header><nav id="superadmin-mobile-nav" aria-label="Navigasi SUPERADMIN seluler" class="hidden grid-cols-2 gap-2 border-t border-[#eceafe] bg-white/95 p-4 sm:grid-cols-5 lg:hidden">${mobileLinks}</nav><main id="superadmin-content" class="mx-auto w-full max-w-[1600px] flex-1 px-4 py-6 sm:px-6 sm:py-8 lg:px-8"><div data-superadmin-section=""></div></main><footer class="border-t border-[#eceafe] bg-white/70 px-4 py-5 text-center text-[11px] font-semibold text-muted sm:px-6 lg:px-8">© 2026 Raja Emas Indonesia | Sistem Antrian</footer></div></div>`;
    root.innerHTML = html;
    R.hydrateIcons(root);
    root.onclick = (event) => {
      const logoutBtn = event.target.closest("[data-superadmin-logout]");
      if (logoutBtn) { logout(); return; }
      const toggle = event.target.closest("[data-superadmin-mobile-toggle]");
      if (toggle) {
        const nav = root.querySelector("#superadmin-mobile-nav");
        if (!nav) return;
        const isHidden = nav.classList.contains("hidden");
        nav.classList.toggle("hidden", !isHidden);
        if (isHidden) nav.classList.add("grid");
        toggle.setAttribute("aria-expanded", isHidden ? "true" : "false");
        toggle.setAttribute("aria-label", isHidden ? "Tutup menu" : "Buka menu");
        toggle.innerHTML = R.icon(isHidden ? "xmark" : "bars", "", "lg");
        return;
      }
    };
    const ctx = { session, modal: ensureModal(), logout };
    const mountEl = root.querySelector("[data-superadmin-section]");
    const mountFn = SA.sections[sectionId];
    if (mountFn) currentMount = mountFn(mountEl, ctx) || null;
  }

  function renderLogin() {
    const tpl = root.querySelector("template[data-superadmin-login-template]");
    if (!tpl) return;
    root.onclick = null;
    root.innerHTML = tpl.innerHTML;
    const screen = root.querySelector("[data-login-screen]");
    if (!screen) return;
    R.hydrateIcons(screen);
    R.initLogin(screen, {
      mode: "superadmin",
      authMethod: "local",
      showTabs: false,
      onSuccess(token, user) {
        if (!user.active) throw new Error("Akun Anda tidak aktif. Hubungi administrator.");
        if (user.role !== "superadmin") throw new Error("Akses khusus SUPERADMIN. Untuk admin cabang atau petugas, silakan login di halaman utama (/).");
        R.setAccessToken(token);
        R.setStoredUser(user);
        session = user;
        renderShell();
      },
    });
  }

  function logout() {
    if (currentMount && typeof currentMount.destroy === "function") { try { currentMount.destroy(); } catch {} }
    currentMount = null;
    if (modal) modal.close();
    R.clearAccessToken();
    session = null;
    renderLogin();
  }

  window.addEventListener("antrian:auth-expired", () => { logout(); });

  (async function boot() {
    const token = R.getAccessToken();
    if (!token) { renderLogin(); return; }
    try {
      const user = await R.api.me();
      if (!user.active) { R.clearAccessToken(); renderLogin(); return; }
      if (user.role !== "superadmin") { window.location.replace("/admin"); return; }
      R.setStoredUser(user);
      session = user;
      renderShell();
    } catch (err) {
      R.clearAccessToken();
      renderLogin();
    }
  })();
})();
