"use client";

import { useEffect } from "react";

const CURRENT_BUILD_ID = process.env.NEXT_PUBLIC_BUILD_ID ?? "dev";
const MIN_CHECK_GAP_MS = 30_000;

export function BuildVersionWatcher() {
  useEffect(() => {
    if (process.env.NODE_ENV !== "production" || !CURRENT_BUILD_ID || CURRENT_BUILD_ID === "dev") {
      return;
    }

    let cancelled = false;
    let reloading = false;
    let lastCheckedAt = 0;

    const checkVersion = async () => {
      if (cancelled || reloading) return;
      const now = Date.now();
      if (now - lastCheckedAt < MIN_CHECK_GAP_MS) return;
      lastCheckedAt = now;
      try {
        const res = await fetch(`/build-id?t=${now}`, {
          cache: "no-store",
          headers: { "Cache-Control": "no-cache" },
        });
        if (!res.ok) return;
        const data = (await res.json()) as { buildId?: string };
        if (!cancelled && data?.buildId && data.buildId !== CURRENT_BUILD_ID) {
          reloading = true;
          window.location.reload();
        }
      } catch {
        // Ignore transient network failures
      }
    };

    const onFocusOrOnline = () => {
      if (document.visibilityState === "visible") {
        void checkVersion();
      }
    };

    window.addEventListener("focus", onFocusOrOnline);
    window.addEventListener("online", onFocusOrOnline);
    document.addEventListener("visibilitychange", onFocusOrOnline);

    return () => {
      cancelled = true;
      window.removeEventListener("focus", onFocusOrOnline);
      window.removeEventListener("online", onFocusOrOnline);
      document.removeEventListener("visibilitychange", onFocusOrOnline);
    };
  }, []);

  return null;
}
