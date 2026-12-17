(function () {
  const R = window.REI;
  const COPY = {
    portal: { title: "Sistem Manajemen", description: "Masuk dengan Username & PIN Monitoring CS untuk mengakses dashboard cabang atau loket.", submitLabel: "Masuk" },
    counter: { title: "Layanan Pemanggilan", description: "Masuk dengan Username & PIN Monitoring CS untuk mengelola antrian pada counter Anda.", submitLabel: "Masuk ke Counter" },
    superadmin: { title: "Portal Superadmin", description: "Masukkan email dan kata sandi Superadmin untuk mengelola seluruh cabang dan pengaturan sistem.", submitLabel: "Masuk Superadmin" },
  };

  function applyAuthMethod(root, method, mode, showTabs) {
    const isMcs = method === "monitor_cs";
    const copy = COPY[mode] || COPY.portal;
    root.setAttribute("data-auth-method", method);
    const desc = root.querySelector("[data-login-desc]");
    if (desc) desc.textContent = copy.description;
    const emailLabel = root.querySelector("[data-login-email-label]");
    if (emailLabel) emailLabel.textContent = isMcs ? "Username" : "Email Address";
    const email = root.querySelector("[data-login-email]");
    if (email) {
      email.type = isMcs ? "text" : "email";
      email.placeholder = isMcs ? "Masukkan username Monitoring CS" : "nama@rajaemasindonesia.co.id";
    }
    const passLabel = root.querySelector("[data-login-pass-label]");
    if (passLabel) passLabel.textContent = isMcs ? "PIN" : "Password";
    const pass = root.querySelector("[data-login-password]");
    if (pass) {
      pass.placeholder = isMcs ? "Masukkan PIN Monitoring CS" : "Masukkan kata sandi";
      if (isMcs) pass.setAttribute("inputmode", "numeric"); else pass.removeAttribute("inputmode");
    }
    const forgot = root.querySelector("[data-login-forgot]");
    if (forgot) forgot.classList.toggle("hidden", isMcs);
    const submitLabel = root.querySelector("[data-login-submit-label]");
    if (submitLabel) submitLabel.textContent = copy.submitLabel;
    if (showTabs) {
      root.querySelectorAll("[data-auth-tab]").forEach((tab) => {
        const active = tab.getAttribute("data-auth-tab") === method;
        tab.setAttribute("aria-selected", active ? "true" : "false");
        tab.className = "rounded-lg px-3 py-2 text-xs font-extrabold transition " + (active ? "bg-white text-brand shadow-sm" : "text-muted hover:text-ink");
      });
    }
  }

  function showLoginError(root, message) {
    const box = root.querySelector("[data-login-error]");
    if (!box) return;
    if (!message) { box.className = "hidden"; box.innerHTML = ""; return; }
    box.className = "";
    box.innerHTML = R.alertHtml("danger", null, R.escapeHtml(message));
    R.hydrateIcons(box);
  }

  function setSubmitting(root, submitting) {
    const btn = root.querySelector("[data-login-submit]");
    const iconEl = root.querySelector("[data-login-submit-icon]");
    if (btn) { btn.disabled = submitting; if (submitting) btn.setAttribute("aria-busy", "true"); else btn.removeAttribute("aria-busy"); }
    if (iconEl) iconEl.innerHTML = submitting ? R.icon("spinner", "", "sm", true) : R.icon("lock");
  }

  function initLogin(root, opts) {
    const mode = opts.mode || root.getAttribute("data-login-mode") || "portal";
    const showTabs = opts.showTabs !== undefined ? opts.showTabs : Boolean(root.querySelector("[data-auth-tab]"));
    let method = opts.authMethod || root.getAttribute("data-auth-method") || "monitor_cs";
    applyAuthMethod(root, method, mode, showTabs);
    const email = root.querySelector("[data-login-email]");
    const password = root.querySelector("[data-login-password]");
    const toggle = root.querySelector("[data-login-toggle]");
    if (toggle && password) {
      toggle.addEventListener("click", () => {
        const show = password.type === "password";
        password.type = show ? "text" : "password";
        toggle.textContent = show ? "Sembunyikan" : "Tampilkan";
        toggle.setAttribute("aria-label", show ? "Sembunyikan" : "Tampilkan");
      });
    }
    if (showTabs) {
      root.querySelectorAll("[data-auth-tab]").forEach((tab) => {
        tab.addEventListener("click", () => {
          method = tab.getAttribute("data-auth-tab");
          applyAuthMethod(root, method, mode, showTabs);
          showLoginError(root, null);
          if (opts.onAuthMethodChange) opts.onAuthMethodChange(method);
        });
      });
    }
    const form = root.querySelector("[data-login-form]");
    if (form) {
      form.addEventListener("submit", async (event) => {
        event.preventDefault();
        const value = email ? email.value : "";
        const secret = password ? password.value : "";
        if (!value.trim() || !secret) {
          showLoginError(root, method === "monitor_cs" ? "Masukkan username dan PIN Monitoring CS." : mode === "superadmin" ? "Masukkan email dan kata sandi Superadmin." : "Masukkan email dan kata sandi.");
          return;
        }
        setSubmitting(root, true);
        showLoginError(root, null);
        try {
          let token, user;
          if (method === "monitor_cs") {
            const result = await R.api.staffLogin(value.trim(), secret);
            if (!result.user.active) throw new Error("Akun Anda tidak aktif. Hubungi administrator.");
            token = result.access_token; user = result.user;
          } else {
            const result = await R.api.login(value.trim(), secret);
            token = result.access_token; user = result.user;
          }
          if (opts.onSuccess) {
            await opts.onSuccess(token, user);
          } else {
            R.setAccessToken(token); R.setStoredUser(user);
            window.location.href = roleHomePath(user.role);
          }
        } catch (err) {
          showLoginError(root, R.errorMessage(err));
        } finally {
          setSubmitting(root, false);
        }
      });
    }
    return {
      getMethod() { return method; },
      setMethod(next) { method = next; applyAuthMethod(root, next, mode, showTabs); },
      getEmail() { return email ? email.value : ""; },
      getPassword() { return password ? password.value : ""; },
      setError(message) { showLoginError(root, message); },
      setSubmitting(value) { setSubmitting(root, value); },
    };
  }

  function roleHomePath(role) {
    if (role === "superadmin") return "/superadmin";
    if (role === "admin") return "/admin";
    return "/loket";
  }

  R.initLogin = initLogin;
  R.roleHomePath = roleHomePath;
  R.showLoginError = showLoginError;

  document.addEventListener("DOMContentLoaded", async () => {
    const root = document.querySelector("[data-home-root]");
    if (!root) return;
    const checking = root.querySelector("[data-home-checking]");
    const loginWrap = root.querySelector("[data-home-login]");
    let login = null;
    const showLogin = () => {
      if (checking) checking.classList.add("hidden");
      if (loginWrap) loginWrap.classList.remove("hidden");
      if (!login) {
        const screen = root.querySelector("[data-login-screen]");
        login = initLogin(screen, {
          mode: "portal",
          authMethod: "monitor_cs",
          showTabs: false,
          onSuccess(token, user) { R.setAccessToken(token); R.setStoredUser(user); window.location.replace(roleHomePath(user.role)); },
        });
      }
    };
    const token = R.getAccessToken();
    if (!token) { showLogin(); return; }
    const stored = R.getStoredUser();
    if (stored && ["superadmin", "admin", "staff"].includes(stored.role)) {
      window.location.replace(roleHomePath(stored.role));
      return;
    }
    try {
      const user = await R.api.me();
      if (!user.active) throw new Error("Akun Anda tidak aktif.");
      R.setStoredUser(user);
      window.location.replace(roleHomePath(user.role));
    } catch {
      R.clearAccessToken();
      showLogin();
    }
  });
})();
