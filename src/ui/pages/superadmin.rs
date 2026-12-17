use maud::{Markup, html};

use crate::ui::components::login_screen;
use crate::ui::icons::icon_markup;
use crate::ui::layout::page_with_scripts;

fn kiosk_bg() -> Markup {
    html! {
        div aria-hidden="true" class="pointer-events-none fixed inset-0 overflow-hidden" {
            div class="absolute -left-56 -top-96 h-[820px] w-[820px] rounded-full" style="background:radial-gradient(circle, rgba(146,128,238,0.22) 0%, rgba(146,128,238,0.08) 40%, rgba(146,128,238,0) 70%)" {}
            div class="absolute -bottom-80 -right-60 h-[860px] w-[860px] rounded-full" style="background:radial-gradient(circle, rgba(225,193,98,0.24) 0%, rgba(225,193,98,0.08) 40%, rgba(225,193,98,0) 70%)" {}
            svg class="h-full w-full" viewBox="0 0 1280 800" preserveAspectRatio="xMidYMid slice" {
                defs {
                    pattern id="bgKawungSuperadmin" width="72" height="72" patternUnits="userSpaceOnUse" {
                        g fill="none" stroke="#b78e1a" stroke-width="1.2" {
                            ellipse cx="36" cy="17" rx="8" ry="14" {}
                            ellipse cx="36" cy="55" rx="8" ry="14" {}
                            ellipse cx="17" cy="36" rx="14" ry="8" {}
                            ellipse cx="55" cy="36" rx="14" ry="8" {}
                            circle cx="0" cy="0" r="3" {}
                            circle cx="72" cy="0" r="3" {}
                            circle cx="0" cy="72" r="3" {}
                            circle cx="72" cy="72" r="3" {}
                        }
                        circle cx="36" cy="36" r="2.5" fill="#b78e1a" {}
                    }
                    radialGradient id="bgKawungFadeSuperadmin" cx="58%" cy="56%" r="72%" {
                        stop offset="0" stop-color="#000" {}
                        stop offset=".38" stop-color="#2a2a2a" {}
                        stop offset="1" stop-color="#fff" {}
                    }
                    mask id="bgKawungMaskSuperadmin" {
                        rect width="1280" height="800" fill="url(#bgKawungFadeSuperadmin)" {}
                    }
                }
                rect width="1280" height="800" fill="url(#bgKawungSuperadmin)" opacity=".32" mask="url(#bgKawungMaskSuperadmin)" {}
            }
        }
    }
}

fn superadmin_body() -> Markup {
    html! {
        div data-superadmin-root="" {
            main class="relative flex min-h-dvh items-center justify-center overflow-hidden bg-[#f6f6ff] px-4 text-[#0f052c]" {
                (kiosk_bg())
                div class="relative z-[1] rounded-3xl border border-[#eceafe] bg-white/85 px-8 py-6 shadow-[0_18px_45px_-24px_rgba(55,31,118,0.28)] backdrop-blur-xl" {
                    div class="flex min-h-48 flex-col items-center justify-center gap-3 text-muted" role="status" {
                        (icon_markup("spinner", "text-brand", "xl", true, None))
                        p class="text-sm font-bold" { "Memeriksa akses SUPERADMIN..." }
                    }
                }
            }
            template data-superadmin-login-template="" {
                (login_screen("superadmin", "local", false))
            }
        }
    }
}

pub fn superadmin() -> Markup {
    page_with_scripts(
        "Superadmin · Antrian REI",
        "",
        superadmin_body(),
        &[
            "/static/js/admin-common.js",
            "/static/js/login.js",
            "/static/js/superadmin.js",
            "/static/js/superadmin-counters.js",
            "/static/js/superadmin-ops.js",
            "/static/js/superadmin-support.js",
            "/static/js/superadmin-crm.js",
            "/static/js/superadmin-settings.js",
        ],
    )
}
