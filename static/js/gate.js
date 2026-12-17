(function () {
  const R = window.REI;

  R.mountBranchDeviceGate = function (opts) {
    const root = document.querySelector("[data-device-gate]");
    if (!root) return;
    const label = opts.label || root.getAttribute("data-gate-label") || "Perangkat";
    const checking = root.querySelector("[data-gate-checking]");
    const loginWrap = root.querySelector("[data-gate-login]");
    const setup = root.querySelector("[data-gate-setup]");
    const nobranch = root.querySelector("[data-gate-nobranch]");
    const app = root.querySelector("[data-gate-app]");
    const show = (el) => {
      [checking, loginWrap, setup, nobranch, app].forEach((x) => { if (x) x.classList.add("hidden"); });
      if (el) el.classList.remove("hidden");
    };
    const labelEl = setup ? setup.querySelector("p") : null;
    if (labelEl) labelEl.textContent = `Menyiapkan cabang ${label}...`;
    let session = null;
    let token = null;
    let login = null;
    let started = false;

    const logout = () => {
      R.clearAccessToken();
      session = null; token = null; started = false;
      show(loginWrap);
      if (!login) {
        login = R.initLogin(loginWrap.querySelector("[data-login-screen]"), {
          mode: "portal", authMethod: "local", showTabs: false,
          onSuccess(accessToken, user) {
            R.setAccessToken(accessToken); R.setStoredUser(user);
            token = accessToken; session = user;
            proceed();
          },
        });
      }
    };
    const logoutBtn = root.querySelector("[data-gate-logout]");
    if (logoutBtn) logoutBtn.addEventListener("click", logout);
    window.addEventListener("antrian:auth-expired", () => { if (session) logout(); });

    function syncBranch() {
      const params = new URLSearchParams(window.location.search);
      const requested = (params.get("branch") || "").trim().toUpperCase();
      if (session.role === "superadmin") {
        const code = requested || "PUSAT";
        return { branchCode: code };
      }
      const assigned = (session.branch && session.branch.code ? session.branch.code : "").trim().toUpperCase();
      if (assigned && requested && requested !== assigned) {
        params.set("branch", assigned);
        const nextUrl = `${window.location.pathname}?${params.toString()}${window.location.hash}`;
        window.history.replaceState(null, "", nextUrl);
      }
      return { branchCode: assigned };
    }

    function proceed() {
      show(setup);
      const { branchCode } = syncBranch();
      if (session.role !== "superadmin" && !branchCode) { show(nobranch); return; }
      show(app);
      if (!started) {
        started = true;
        opts.onReady({ session, branchCode, onLogout: logout, app });
      } else if (opts.onBranchChange) {
        opts.onBranchChange(branchCode);
      }
    }

    const storedToken = R.getAccessToken();
    if (!storedToken) {
      show(loginWrap);
      login = R.initLogin(loginWrap.querySelector("[data-login-screen]"), {
        mode: "portal", authMethod: "local", showTabs: false,
        onSuccess(accessToken, user) {
          R.setAccessToken(accessToken); R.setStoredUser(user);
          token = accessToken; session = user;
          proceed();
        },
      });
      return;
    }
    token = storedToken;
    R.api.me().then((user) => {
      if (!user.active) throw new Error("Akun Anda tidak aktif. Hubungi administrator.");
      session = user;
      R.setStoredUser(user);
      proceed();
    }).catch(() => {
      R.clearAccessToken();
      token = null;
      show(loginWrap);
      login = R.initLogin(loginWrap.querySelector("[data-login-screen]"), {
        mode: "portal", authMethod: "local", showTabs: false,
        onSuccess(accessToken, user) {
          R.setAccessToken(accessToken); R.setStoredUser(user);
          token = accessToken; session = user;
          proceed();
        },
      });
    });
  };
})();
