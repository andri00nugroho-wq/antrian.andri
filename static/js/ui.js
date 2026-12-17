(function () {
  "use strict";

  const API_BASE = "";
  const TOKEN_KEY = "antrian_access_token";
  const USER_KEY = "antrian_user";

  class ApiError extends Error {
    constructor(message, status, details) {
      super(message);
      this.name = "ApiError";
      this.status = status;
      this.details = details;
    }
  }

  function escapeHtml(value) {
    return String(value == null ? "" : value)
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;")
      .replace(/'/g, "&#39;");
  }

  function icon(name, cls, size, spin, title) {
    if (name === "goldBar") {
      const klass = cls ? `shrink-0 rounded object-contain ${cls}` : "h-5 w-5 shrink-0 rounded object-contain";
      return `<img src="/emas-rei.webp?v=24f8d70b" alt="" aria-hidden="true" class="${escapeHtml(klass)}">`;
    }
    const data = window.REI_ICONS && window.REI_ICONS[name];
    if (!data) return "";
    const classes = [`svg-inline--fa`, `fa-${data.f}`];
    if (cls) classes.push(cls);
    if (spin) classes.push("fa-spin");
    classes.push("fa-fw");
    classes.push(`fa-${size || "sm"}`);
    const titleEl = title ? `<title>${escapeHtml(title)}</title>` : "";
    return `<svg aria-hidden="${title ? "false" : "true"}" focusable="false" data-prefix="${data.p}" data-icon="${data.f}" class="${classes.join(" ")}" role="img" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${data.w} ${data.h}">${titleEl}<path fill="currentColor" d="${data.d}"></path></svg>`;
  }

  function getAccessToken() {
    try { return window.localStorage.getItem(TOKEN_KEY); } catch { return null; }
  }
  function setAccessToken(token) {
    window.localStorage.setItem(TOKEN_KEY, token);
  }
  function getStoredUser() {
    try {
      const value = window.localStorage.getItem(USER_KEY);
      return value ? JSON.parse(value) : null;
    } catch { return null; }
  }
  function setStoredUser(user) {
    window.localStorage.setItem(USER_KEY, JSON.stringify(user));
  }

  const readCache = new Map();
  const readInFlight = new Map();
  function cachedGet(key, ttlMs, loader) {
    const now = Date.now();
    const hit = readCache.get(key);
    if (hit && now - hit.at < ttlMs) return Promise.resolve(hit.data);
    const pending = readInFlight.get(key);
    if (pending) return pending;
    const req = loader().then((data) => {
      readCache.set(key, { at: Date.now(), data });
      return data;
    }).finally(() => readInFlight.delete(key));
    readInFlight.set(key, req);
    return req;
  }
  function invalidateReadCache(prefix) {
    if (!prefix) { readCache.clear(); readInFlight.clear(); return; }
    for (const k of Array.from(readCache.keys())) if (k.startsWith(prefix)) readCache.delete(k);
  }
  let branchesCache = null;
  let branchesInFlight = null;
  const BRANCHES_CACHE_TTL_MS = 30000;
  function invalidateSuperadminBranchesCache() { branchesCache = null; branchesInFlight = null; }
  function clearAccessToken() {
    invalidateSuperadminBranchesCache();
    invalidateReadCache();
    try {
      window.localStorage.removeItem(TOKEN_KEY);
      window.localStorage.removeItem(USER_KEY);
    } catch {}
  }

  function queryString(query) {
    if (!query) return "";
    const params = new URLSearchParams();
    Object.entries(query).forEach(([key, value]) => {
      if (value !== undefined && value !== null && value !== "") params.set(key, String(value));
    });
    const result = params.toString();
    return result ? `?${result}` : "";
  }

  async function request(path, init = {}, timeoutMs = 20000) {
    const token = getAccessToken();
    const headers = new Headers(init.headers);
    if (init.body && !(init.body instanceof FormData) && !headers.has("Content-Type")) {
      headers.set("Content-Type", "application/json");
    }
    if (token) headers.set("Authorization", `Bearer ${token}`);
    const controller = new AbortController();
    const timeout = setTimeout(() => controller.abort(), timeoutMs);
    const abort = () => controller.abort();
    if (init.signal) {
      if (init.signal.aborted) controller.abort();
      else init.signal.addEventListener("abort", abort, { once: true });
    }
    const fetchInit = Object.assign({ cache: "no-store" }, init, { headers, signal: controller.signal });
    try {
      const response = await fetch(`${API_BASE}${path}`, fetchInit);
      const text = await response.text();
      let payload = null;
      if (text) {
        try { payload = JSON.parse(text); } catch { payload = text; }
      }
      if (!response.ok) {
        if (response.status === 401 && token && path !== "/api/auth/login" && path !== "/api/auth/staff-login") {
          clearAccessToken();
          window.dispatchEvent(new Event("antrian:auth-expired"));
        }
        const detail = payload;
        const message =
          (detail && typeof detail.detail === "string" && detail.detail) ||
          (detail && typeof detail.message === "string" && detail.message) ||
          (typeof payload === "string" && payload) ||
          `Permintaan gagal (${response.status})`;
        throw new ApiError(message, response.status, payload);
      }
      return response.status === 204 ? undefined : payload;
    } catch (error) {
      if (error instanceof DOMException && error.name === "AbortError") {
        throw new ApiError("Koneksi ke server terlalu lama. Periksa jaringan lalu coba lagi.", 408);
      }
      if (error instanceof TypeError) {
        throw new ApiError("Tidak dapat terhubung ke server. Periksa koneksi atau coba lagi.", 0);
      }
      throw error;
    } finally {
      clearTimeout(timeout);
      if (init.signal) init.signal.removeEventListener("abort", abort);
    }
  }

  const post = (path, body, timeoutMs) => request(path, { method: "POST", body: body === undefined ? undefined : JSON.stringify(body) }, timeoutMs);
  const patch = (path, body) => request(path, { method: "PATCH", body: body === undefined ? undefined : JSON.stringify(body) });
  const put = (path, body) => request(path, { method: "PUT", body: body === undefined ? undefined : JSON.stringify(body) });
  const remove = (path) => request(path, { method: "DELETE" });

  function mediaUrl(value) {
    if (!value || !value.startsWith("/api/media/")) return value;
    return `${API_BASE}${value}`;
  }

  const api = {
    health: () => request("/api/health"),
    publicBranches: () => request("/api/public/branches"),
    kioskCustomerLookup: (phone, branch) => request(`/api/kiosk/customer-lookup${queryString({ phone, branch })}`),
    createKioskTicket: (serviceId, branch, customerName, phone, idempotencyKey) =>
      request(`/api/kiosk/tickets${queryString({ branch })}`, {
        method: "POST",
        body: JSON.stringify({ service_id: serviceId, customer_name: customerName, phone: phone }),
        headers: idempotencyKey ? { "Idempotency-Key": idempotencyKey } : undefined,
      }, 25000),
    backupTicket: (serviceId, customerName, phone) => post("/api/tickets/backup", {
      service_id: serviceId,
      customer_name: customerName || undefined,
      phone: phone || undefined,
    }),
    ticket: (token) => request(`/api/tickets/${encodeURIComponent(token)}`),
    ticketRatingInfo: (token) => request(`/api/tickets/${encodeURIComponent(token)}/rating`),
    cancelTicket: (token) => post(`/api/tickets/${encodeURIComponent(token)}/cancel`),
    surveyTicket: (token, rating, comment) => post(`/api/tickets/${encodeURIComponent(token)}/survey`, { rating, comment: comment || undefined }),
    display: (branch) => request(`/api/display${queryString({ branch })}`),
    tvVideoPlayback: (branch, clientId, action) => request(`/api/display/video-playback${queryString({ branch })}`, {
      method: "POST", body: JSON.stringify({ client_id: clientId, action }),
    }, 7000),
    displayTtsUrl: (text) => `${API_BASE}/api/display/tts${queryString({ text })}`,
    lmReiPrices: (refresh) => request(`/api/prices/lm-rei${queryString({ refresh: refresh ? "true" : undefined })}`),
    prices: (branch, allRegions) => {
      const url = `/api/prices${queryString({ branch, all_regions: allRegions ? "true" : undefined })}`;
      return cachedGet(`prices:${url}`, 30000, () => request(url));
    },
    login: (email, password) => post("/api/auth/login", { email, password }),
    staffLogin: (username, pin, branch) => post("/api/auth/staff-login", { username, pin, ...(branch ? { branch } : {}) }),
    me: () => request("/api/auth/me"),
    changePassword: (current_password, new_password) => post("/api/auth/change-password", { current_password, new_password }),
    realtimeTicket: (channel) => post("/api/realtime/ticket", { channel }),
    counterMine: (counterId, serviceId, allServices) =>
      request(`/api/counters/mine${queryString({ counter_id: counterId, service_id: serviceId, all_services: allServices })}`),
    callNext: (counterId, serviceId, allServices) =>
      post(`/api/counters/${encodeURIComponent(String(counterId))}/call-next${queryString({ service_id: serviceId, all_services: allServices })}`),
    pauseCounter: (counterId, paused) =>
      post(`/api/counters/${encodeURIComponent(String(counterId))}/pause`, { paused }),
    ticketAction: (ticketId, action, body) =>
      post(`/api/tickets/${encodeURIComponent(String(ticketId))}/${action}`, body),
    counterTicketCrmStatus: (ticketId, sync) =>
      request(`/api/counters/tickets/${encodeURIComponent(String(ticketId))}/crm-status${queryString({ sync: sync ? "true" : undefined })}`),
    dailyReport: (date) => request(`/api/reports/daily${queryString({ date })}`),
    busyHours: (date) => request(`/api/reports/busy-hours${queryString({ date })}`),
    uploadMedia: (file) => {
      const body = new FormData();
      body.append("file", file);
      return request("/api/admin/media", { method: "POST", body }, 300000);
    },
    adminDashboard: (date) => request(`/api/admin/dashboard${queryString({ date })}`),
    adminServices: (branchId) => {
      const query = branchId ? `?branch_id=${encodeURIComponent(String(branchId))}` : "";
      return cachedGet(`admin:services:${branchId ?? "self"}`, 15000, () => request(`/api/admin/services${query}`));
    },
    createService: (body) => { invalidateReadCache("admin:services"); return post("/api/admin/services", body); },
    updateService: (id, body) => { invalidateReadCache("admin:services"); return patch(`/api/admin/services/${encodeURIComponent(String(id))}`, body); },
    deleteService: (id) => { invalidateReadCache("admin:services"); return remove(`/api/admin/services/${encodeURIComponent(String(id))}`); },
    adminCounters: (branchId) => {
      const query = branchId ? `?branch_id=${encodeURIComponent(String(branchId))}` : "";
      return cachedGet(`admin:counters:${branchId ?? "self"}`, 15000, () => request(`/api/admin/counters${query}`));
    },
    adminCounterSource: (branchId) => {
      const query = branchId ? `?branch_id=${encodeURIComponent(String(branchId))}` : "";
      return request(`/api/admin/counters/source${query}`);
    },
    createCounter: (body, branchId) => {
      const query = branchId ? `?branch_id=${encodeURIComponent(String(branchId))}` : "";
      invalidateReadCache("admin:counters");
      return post(`/api/admin/counters${query}`, body);
    },
    updateCounter: (id, body, branchId) => {
      const query = branchId ? `?branch_id=${encodeURIComponent(String(branchId))}` : "";
      invalidateReadCache("admin:counters");
      return patch(`/api/admin/counters/${encodeURIComponent(String(id))}${query}`, body);
    },
    deleteCounter: (id, branchId) => {
      const query = branchId ? `?branch_id=${encodeURIComponent(String(branchId))}` : "";
      invalidateReadCache("admin:counters");
      return remove(`/api/admin/counters/${encodeURIComponent(String(id))}${query}`);
    },
    adminStaff: () => request("/api/admin/staff"),
    createStaff: (body) => post("/api/admin/staff", body),
    updateStaff: (id, body) => patch(`/api/admin/staff/${encodeURIComponent(String(id))}`, body),
    deleteStaff: (id) => remove(`/api/admin/staff/${encodeURIComponent(String(id))}`),
    adminSettings: () => cachedGet("admin:settings", 15000, () => request("/api/admin/settings")),
    adminStaffDirectory: (params = {}) => request(`/api/admin/staff-directory${queryString(params)}`),
    updateSettings: (settings) => { invalidateReadCache("admin:settings"); return put("/api/admin/settings", { settings }); },
    adminTickets: (filters) => request(`/api/admin/tickets${queryString({ ...filters, limit: filters.limit ?? 100 })}`),
    updateXrf: (id, xrfReference, xrfResult) => patch(`/api/admin/tickets/${encodeURIComponent(String(id))}/xrf`, { xrf_reference: xrfReference, xrf_result: xrfResult }),
    adminJobs: (status, limit = 200) => request(`/api/admin/jobs${queryString({ status, limit })}`),
    retryJob: (id) => post(`/api/admin/jobs/${encodeURIComponent(String(id))}/retry`),
    superadminDashboard: () => cachedGet("superadmin:dashboard", 5000, () => request("/api/superadmin/dashboard")),
    superadminBranchTraffic: (branchId) => request(`/api/superadmin/branches/${branchId}/traffic`),
    superadminBranches: (force = false) => {
      const now = Date.now();
      if (!force && branchesCache && now - branchesCache.at < BRANCHES_CACHE_TTL_MS) return Promise.resolve(branchesCache.data);
      if (!force && branchesInFlight) return branchesInFlight;
      branchesInFlight = request("/api/superadmin/branches").then((data) => {
        branchesCache = { at: Date.now(), data };
        return data;
      }).finally(() => { branchesInFlight = null; });
      return branchesInFlight;
    },
    superadminTickets: (filters = {}) => request(`/api/superadmin/tickets${queryString({ ...filters, limit: filters.limit ?? 50, offset: filters.offset ?? 0 })}`),
    superadminTicket: (ticketId) => request(`/api/superadmin/tickets/${encodeURIComponent(String(ticketId))}`),
    superadminDeleteTicket: (ticketId) => remove(`/api/superadmin/tickets/${encodeURIComponent(String(ticketId))}`),
    superadminBulkDeleteTickets: (body) => post("/api/superadmin/tickets/bulk-delete", body),
    superadminActivity: (filters = {}) => request(`/api/superadmin/activity${queryString({ ...filters, limit: filters.limit ?? 50, offset: filters.offset ?? 0 })}`),
    superadminDialIdWebhooks: (filters = {}) => request(`/api/superadmin/webhooks/dial-id${queryString({ limit: filters.limit ?? 50, offset: filters.offset ?? 0 })}`),
    superadminReiBranches: () => request("/api/superadmin/rei-branches"),
    createBranch: (body) => { invalidateSuperadminBranchesCache(); return post("/api/superadmin/branches", body); },
    onboardBranchAdmin: (body) => { invalidateSuperadminBranchesCache(); return post("/api/superadmin/branch-onboarding", body); },
    updateBranch: (id, body) => { invalidateSuperadminBranchesCache(); return patch(`/api/superadmin/branches/${encodeURIComponent(String(id))}`, body); },
    superadminUsers: (filters = {}) => request(`/api/superadmin/users${queryString(filters)}`),
    createManagedUser: (body) => post("/api/superadmin/users", body),
    updateManagedUser: (id, body) => patch(`/api/superadmin/users/${encodeURIComponent(String(id))}`, body),
    unblockManagedUserLogin: (id) => post(`/api/superadmin/users/${encodeURIComponent(String(id))}/unblock-login`),
    superadminBranchServices: (branchId) => request(`/api/superadmin/branches/${encodeURIComponent(String(branchId))}/services`),
    createSuperadminService: (branchId, body) => post(`/api/superadmin/branches/${encodeURIComponent(String(branchId))}/services`, body),
    createSuperadminServiceBatch: (body) => post("/api/superadmin/services/batch", body),
    updateSuperadminService: (id, body) => patch(`/api/superadmin/services/${encodeURIComponent(String(id))}`, body),
    deleteSuperadminService: (id) => remove(`/api/superadmin/services/${encodeURIComponent(String(id))}`),
    deleteManagedUser: (id) => remove(`/api/superadmin/users/${encodeURIComponent(String(id))}`),
    superadminCustomerApiConfig: () => request("/api/superadmin/customer-api-config"),
    superadminUpdateCustomerApiConfig: (body) => put("/api/superadmin/customer-api-config", body),
    superadminCustomers: (filters = {}) => request(`/api/superadmin/customers${queryString(filters)}`),
    superadminCrmCustomers: (filters = {}) => request(`/api/superadmin/crm-customers${queryString(filters)}`),
    superadminBulkDeleteCustomers: (body) => post("/api/superadmin/customers/bulk-delete", body),
    superadminStaffDirectory: (filters = {}) => request(`/api/superadmin/staff-directory${queryString(filters)}`),
    superadminSyncStaffDirectory: () => post("/api/superadmin/staff-directory/sync"),
    superadminWaOverview: () => request("/api/superadmin/whatsapp-overview"),
    superadminWaTemplates: (branchId) => request(`/api/superadmin/wa-templates${branchId ? queryString({ branch_id: branchId }) : ""}`),
    updateSuperadminWaTemplates: (body) => put("/api/superadmin/wa-templates", body),
    superadminTvVideo: (branchId) => request(`/api/superadmin/tv-video${branchId ? queryString({ branch_id: branchId }) : ""}`),
    updateSuperadminTvVideo: (body) => put("/api/superadmin/tv-video", body),
    superadminQueueAutomation: (branchId) => request(`/api/superadmin/queue-automation${branchId ? queryString({ branch_id: branchId }) : ""}`),
    updateSuperadminQueueAutomation: (body) => put("/api/superadmin/queue-automation", body),
    uploadSuperadminMedia: (file) => {
      const body = new FormData();
      body.append("file", file);
      return request("/api/superadmin/media", { method: "POST", body }, 300000);
    },
    superadminSyncBranchStaff: (branchId) => post(`/api/superadmin/branches/${encodeURIComponent(String(branchId))}/sync-staff`),
  };

  // ---- formatting helpers ----
  function pad(n) { return String(n).padStart(2, "0"); }
  function toDateInputValue(date = new Date()) {
    return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
  }
  function formatDate(value, options) {
    if (!value) return "-";
    const date = new Date(value.length === 10 ? `${value}T00:00:00` : value);
    if (Number.isNaN(date.getTime())) return "-";
    return new Intl.DateTimeFormat("id-ID", options ?? { day: "numeric", month: "long", year: "numeric" }).format(date);
  }
  function formatTime(value) {
    if (!value) return "-";
    const timeOnly = /^\d{2}:\d{2}(:\d{2})?$/.test(value);
    const date = new Date(timeOnly ? `1970-01-01T${value}` : value);
    if (Number.isNaN(date.getTime())) return "-";
    return new Intl.DateTimeFormat("id-ID", { hour: "2-digit", minute: "2-digit" }).format(date);
  }
  function formatDateTime(value) {
    if (!value) return "-";
    const date = new Date(value);
    if (Number.isNaN(date.getTime())) return "-";
    return new Intl.DateTimeFormat("id-ID", { day: "numeric", month: "short", year: "numeric", hour: "2-digit", minute: "2-digit" }).format(date);
  }
  function formatClock(date) {
    return new Intl.DateTimeFormat("id-ID", { hour: "2-digit", minute: "2-digit", second: "2-digit", hour12: false }).format(date);
  }
  function minutesLabel(value) {
    if (value == null) return "-";
    if (value <= 1) return "kurang dari 1 menit";
    return `± ${value} menit`;
  }
  const ticketStatus = {
    waiting: { label: "Menunggu", tone: "neutral" },
    called: { label: "Dipanggil", tone: "warning" },
    serving: { label: "Dilayani", tone: "info" },
    completed: { label: "Selesai", tone: "success" },
    skipped: { label: "Dilewati", tone: "warning" },
    cancelled: { label: "Dibatalkan", tone: "danger" },
  };
  function ticketStatusMeta(status) { return ticketStatus[status] ?? { label: status, tone: "neutral" }; }
  function errorMessage(error) {
    if (error instanceof Error) return error.message;
    return "Terjadi kesalahan. Silakan coba kembali.";
  }
  function formatAccountSubtitle(email) {
    const clean = (email ?? "").trim();
    if (!clean) return "";
    if (/^mcs-[0-9a-f-]{36}@monitor-cs\.local$/i.test(clean)) return "Akun Monitoring CS";
    if (clean.toLowerCase().endsWith("@monitor-cs.local")) return `@${clean.slice(0, -"@monitor-cs.local".length)}`;
    return clean;
  }
  function formatBranchDisplayName(name) {
    const clean = (name ?? "").trim();
    if (!clean) return "Raja Emas Indonesia";
    if (/^raja emas indonesia\b/i.test(clean)) return clean;
    return `Raja Emas Indonesia - ${clean}`;
  }
  function formatBranchShortName(name) {
    const clean = (name ?? "").trim();
    if (!clean) return "Raja Emas Indonesia";
    const withoutBrand = clean.replace(/^raja\s+emas(?:\s+indonesia)?\s*[-\u2013\u2014]\s*/i, "").trim();
    const segments = withoutBrand.split(/\s*[-\u2013\u2014]\s*/).map((part) => part.trim()).filter(Boolean);
    return segments.at(-1) ?? (withoutBrand || clean);
  }
  const GOLD_PRODUCT_NAME_OVERRIDES = {
    "LM ANTAM BARU": "LM Antam Baru",
    "LM ANTAM LAMA": "LM Antam Lama",
    "LM NON SERTIF": "LM Non Sertif",
    PALADIUM: "Paladium",
    PLATINUM: "Platinum",
    PERAK: "Perak",
  };
  function formatGoldProductName(value) {
    const clean = String(value || "").replace(/\s*\([^)]*\)/g, "").trim();
    return GOLD_PRODUCT_NAME_OVERRIDES[clean.toUpperCase()] ?? clean;
  }
  function elapsedMinutes(value) {
    if (!value) return 0;
    const difference = Date.now() - new Date(value).getTime();
    return Number.isNaN(difference) ? 0 : Math.max(0, Math.floor(difference / 60000));
  }

  // ---- shared HTML builders ----
  const TONES = {
    neutral: "bg-slate-100 text-slate-600",
    info: "bg-blue-50 text-blue-700",
    warning: "bg-amber-50 text-amber-700",
    success: "bg-emerald-50 text-emerald-700",
    danger: "bg-red-50 text-red-700",
    gold: "bg-gold-soft text-gold-dark",
  };
  function alertHtml(tone = "info", title, body, className) {
    const cfg = {
      info: { icon: "circleInfo", style: "border-blue-100 bg-blue-50 text-blue-800" },
      success: { icon: "circleCheck", style: "border-emerald-100 bg-emerald-50 text-emerald-800" },
      warning: { icon: "warning", style: "border-amber-100 bg-amber-50 text-amber-800" },
      danger: { icon: "warning", style: "border-red-100 bg-red-50 text-red-800" },
    }[tone];
    return `<div role="${tone === "danger" ? "alert" : "status"}" class="flex gap-3 rounded-xl border px-4 py-3 text-sm ${cfg.style}${className ? ` ${className}` : ""}">${icon(cfg.icon, "mt-0.5 shrink-0")}<div class="min-w-0">${title ? `<p class="font-extrabold">${escapeHtml(title)}</p>` : ""}<div class="${title ? "mt-0.5 leading-relaxed" : "leading-relaxed"}">${body}</div></div></div>`;
  }
  function loadingStateHtml(label = "Memuat data...") {
    return `<div class="flex min-h-48 flex-col items-center justify-center gap-3 text-muted" role="status">${icon("spinner", "text-brand", "xl", true)}<p class="text-sm font-bold">${escapeHtml(label)}</p></div>`;
  }
  function errorStateHtml(error, retryAttr) {
    const retry = retryAttr ? `<button type="button" ${retryAttr} class="inline-flex items-center justify-center font-extrabold transition focus-visible:outline-none focus-visible:ring-4 focus-visible:ring-brand/20 border border-line bg-white text-ink hover:border-brand/40 hover:bg-brand-soft/50 min-h-9 gap-2 rounded-lg px-3 text-xs mt-3">${icon("refresh")}Coba lagi</button>` : "";
    return alertHtml("danger", "Data belum dapat dimuat", `<p>${escapeHtml(errorMessage(error))}</p>${retry}`);
  }
  function emptyStateHtml(iconName, title, description, action = "") {
    return `<div class="flex min-h-52 flex-col items-center justify-center px-6 py-10 text-center"><span class="mb-4 flex h-14 w-14 items-center justify-center rounded-2xl bg-brand-soft text-xl text-brand">${icon(iconName || "ticket", "", "lg")}</span><h3 class="font-extrabold text-ink">${escapeHtml(title)}</h3><p class="mt-1 max-w-md text-sm leading-relaxed text-muted">${escapeHtml(description)}</p>${action ? `<div class="mt-5">${action}</div>` : ""}</div>`;
  }
  function badgeHtml(tone, label, className) {
    return `<span class="inline-flex items-center gap-1.5 rounded-full px-2.5 py-1 text-[11px] font-extrabold ${TONES[tone || "neutral"] || TONES.neutral}${className ? ` ${className}` : ""}">${label}</span>`;
  }
  function ticketBadgeHtml(status) {
    const meta = ticketStatusMeta(status);
    return badgeHtml(meta.tone, escapeHtml(meta.label));
  }
  function buttonClasses(variant = "primary", size = "md", extra = "") {
    const variants = {
      primary: "bg-brand text-white shadow-sm shadow-brand/20 hover:bg-brand-dark",
      gold: "bg-gold text-navy shadow-sm shadow-gold/20 hover:bg-[#e1c162]",
      secondary: "bg-brand-soft text-brand-dark hover:bg-[#d7d4fc]",
      outline: "border border-line bg-white text-ink hover:border-brand/40 hover:bg-brand-soft/50",
      ghost: "text-ink hover:bg-slate-100",
      danger: "bg-red-600 text-white shadow-sm hover:bg-red-700",
      dark: "bg-navy text-white shadow-sm hover:bg-navy-soft",
    };
    const sizes = {
      sm: "min-h-9 gap-2 rounded-lg px-3 text-xs",
      md: "min-h-11 gap-2 rounded-xl px-4 text-sm",
      lg: "min-h-13 gap-2.5 rounded-xl px-6 text-base",
      icon: "h-10 w-10 rounded-xl",
    };
    return `inline-flex items-center justify-center font-extrabold transition focus-visible:outline-none focus-visible:ring-4 focus-visible:ring-brand/20 disabled:pointer-events-none disabled:opacity-50 ${variants[variant] || variants.primary} ${sizes[size] || sizes.md}${extra ? ` ${extra}` : ""}`;
  }
  function buttonHtml({ variant = "primary", size = "md", icon: ic, label = "", className = "", attrs = "", loading = false, disabled = false } = {}) {
    const icHtml = loading ? icon("spinner", "", "sm", true) : ic ? icon(ic) : "";
    return `<button type="button" class="${buttonClasses(variant, size, className)}"${disabled || loading ? " disabled" : ""}${loading ? ' aria-busy="true"' : ""} ${attrs}>${icHtml}${label}</button>`;
  }

  // ---- toast? not in reference ----

  // ---- TopLoader ----
  function initTopLoader() {
    const bar = document.querySelector("[data-top-loader] > div");
    const wrap = document.querySelector("[data-top-loader]");
    if (!bar || !wrap) return;
    let active = false, trickle = null, hideTimer = null, safety = null, progress = 0;
    const setProgress = (v) => { progress = v; bar.style.width = `${v}%`; };
    const clearTimers = () => {
      if (trickle) { clearInterval(trickle); trickle = null; }
      if (hideTimer) { clearTimeout(hideTimer); hideTimer = null; }
      if (safety) { clearTimeout(safety); safety = null; }
    };
    const done = () => {
      if (!active) return;
      active = false;
      clearTimers();
      setProgress(100);
      hideTimer = setTimeout(() => { wrap.style.opacity = "0"; setProgress(0); }, 220);
    };
    window.addEventListener("antrian:load-start", () => {
      clearTimers();
      active = true;
      wrap.style.opacity = "1";
      if (!(progress > 15 && progress < 90)) setProgress(15);
      trickle = setInterval(() => {
        if (progress >= 90) return;
        const step = progress < 50 ? 12 : progress < 75 ? 6 : 2;
        setProgress(Math.min(90, progress + step));
      }, 180);
      safety = setTimeout(done, 10000);
    });
    window.addEventListener("antrian:load-done", done);
  }

  // ---- BuildVersionWatcher ----
  function initBuildWatcher() {
    const meta = document.querySelector('meta[name="rei-build-id"]');
    const current = meta ? meta.getAttribute("content") : "";
    if (!current) return;
    let reloading = false;
    const check = async () => {
      try {
        const res = await fetch("/build-id", { cache: "no-store", headers: { "Cache-Control": "no-cache" } });
        if (!res.ok) return;
        const data = await res.json();
        if (!reloading && data && data.buildId && data.buildId !== current) {
          reloading = true;
          window.location.reload();
        }
      } catch {}
    };
    const onFocusOrOnline = () => { if (document.visibilityState === "visible") check(); };
    window.addEventListener("focus", onFocusOrOnline);
    window.addEventListener("online", onFocusOrOnline);
    document.addEventListener("visibilitychange", onFocusOrOnline);
    setInterval(() => { if (document.visibilityState === "visible") check(); }, 60000);
  }

  // ---- simple websocket queue hook fallback polling ----
  function useQueueSocket(channel, onMessage, opts = {}) {
    if (!channel) { if (opts.onStatus) opts.onStatus("offline"); return { get status() { return "offline"; }, close() {} }; }
    let ws = null, closed = false, pollTimer = null, retryTimer = null, initialTimer = null, heartbeatTimer = null;
    let attempts = 0, connected = false, pollInFlight = false, lastPong = 0;
    let status = "connecting";
    const setStatus = (s) => { status = s; if (opts.onStatus) opts.onStatus(s); };
    const poll = async (force = false) => {
      if (closed || (!force && connected) || pollInFlight || !opts.fallback) return;
      pollInFlight = true;
      try { await opts.fallback(); } catch {} finally { pollInFlight = false; }
    };
    const clearHeartbeat = () => { if (heartbeatTimer) clearInterval(heartbeatTimer); heartbeatTimer = null; };
    const scheduleReconnect = () => {
      if (closed || retryTimer) return;
      connected = false;
      setStatus("reconnecting");
      void poll();
      const delay = Math.min(30000, 1000 * 2 ** attempts) + Math.floor(Math.random() * 600);
      attempts += 1;
      retryTimer = setTimeout(() => { retryTimer = null; connect(); }, delay);
    };
    const connect = async () => {
      if (closed) return;
      clearHeartbeat();
      setStatus(attempts > 0 ? "reconnecting" : "connecting");
      let authToken = opts.token;
      if (opts.getToken) {
        try { authToken = await opts.getToken(); } catch { scheduleReconnect(); return; }
      } else if (authToken === undefined) {
        authToken = channel.startsWith("counter.") ? getAccessToken() : null;
      }
      if (closed) return;
      try {
        const proto = window.location.protocol === "https:" ? "wss:" : "ws:";
        const url = new URL(`${proto}//${window.location.host}/ws/${encodeURIComponent(channel)}`);
        if (authToken) url.searchParams.set("token", authToken);
        ws = new WebSocket(url.toString());
      } catch { scheduleReconnect(); return; }
      ws.onopen = () => {
        if (closed) return;
        const reconnected = attempts > 0;
        connected = true; attempts = 0; lastPong = Date.now();
        setStatus("connected");
        if (reconnected) void poll(true);
        heartbeatTimer = setInterval(() => {
          if (!ws || ws.readyState !== WebSocket.OPEN) return;
          if (Date.now() - lastPong > 45000) { ws.close(); return; }
          ws.send("ping");
        }, 15000);
      };
      ws.onmessage = (ev) => {
        if (closed) return;
        try {
          const msg = JSON.parse(String(ev.data));
          if (msg.event === "pong" || msg.event === "connected") lastPong = Date.now();
          if (onMessage) onMessage(msg);
        } catch {}
      };
      ws.onerror = () => { try { ws && ws.close(); } catch {} };
      ws.onclose = () => { clearHeartbeat(); ws = null; scheduleReconnect(); };
    };
    const onVisibilityChange = () => { if (document.visibilityState === "visible" && !connected) void poll(); };
    initialTimer = setTimeout(() => { initialTimer = null; void connect(); }, 0);
    pollTimer = setInterval(() => { if (!connected) void poll(); }, Math.max(opts.pollInterval ?? 10000, 3000));
    document.addEventListener("visibilitychange", onVisibilityChange);
    return {
      get status() { return status; },
      close() {
        closed = true; connected = false;
        if (retryTimer) clearTimeout(retryTimer);
        if (initialTimer) clearTimeout(initialTimer);
        if (pollTimer) clearInterval(pollTimer);
        clearHeartbeat();
        document.removeEventListener("visibilitychange", onVisibilityChange);
        if (ws) { ws.onclose = null; ws.onerror = null; try { ws.close(); } catch {} }
      },
    };
  }

  function hydrateIcons(root = document) {
    root.querySelectorAll("[data-icon]:not(svg)").forEach((el) => {
      const name = el.getAttribute("data-icon");
      const spin = el.classList.contains("animate-spin");
      const size = el.getAttribute("data-icon-size") || "";
      const cls = el.getAttribute("data-icon-class") || "";
      const title = el.getAttribute("data-icon-title") || null;
      el.innerHTML = icon(name, cls, size, spin, title);
      el.removeAttribute("data-icon");
    });
  }

  window.REI = {
    hydrateIcons,
    ApiError, api, request, post, patch, put, remove,
    getAccessToken, setAccessToken, getStoredUser, setStoredUser, clearAccessToken,
    invalidateReadCache, invalidateSuperadminBranchesCache, mediaUrl, queryString,
    escapeHtml, icon, TONES, alertHtml, loadingStateHtml, errorStateHtml, emptyStateHtml,
    badgeHtml, ticketBadgeHtml, buttonClasses, buttonHtml,
    toDateInputValue, formatDate, formatTime, formatDateTime, formatClock, minutesLabel,
    ticketStatusMeta, errorMessage, formatAccountSubtitle, formatBranchDisplayName,
    formatBranchShortName, formatGoldProductName, elapsedMinutes, useQueueSocket,
  };

  function initMobileMenu() {
    const toggle = document.querySelector("[data-mobile-menu-toggle]");
    const menu = document.querySelector("[data-mobile-menu]");
    if (!toggle || !menu) return;
    toggle.addEventListener("click", () => {
      const willOpen = menu.classList.contains("hidden");
      menu.classList.toggle("hidden", !willOpen);
      toggle.setAttribute("aria-expanded", willOpen ? "true" : "false");
      toggle.setAttribute("aria-label", willOpen ? "Tutup menu" : "Buka menu");
    });
  }

  document.addEventListener("DOMContentLoaded", () => {
    hydrateIcons();
    initTopLoader();
    initBuildWatcher();
    initMobileMenu();
  });
})();
