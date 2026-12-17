use maud::{Markup, html};

use crate::ui::components::{login_screen, public_shell};
use crate::ui::layout::page_with_scripts;

pub fn home() -> Markup {
    let body = html! {
        div data-home-root="" {
            main class="flex min-h-dvh items-center justify-center bg-[#120729] px-4 text-white" data-home-checking="" {
                div class="flex min-h-48 flex-col items-center justify-center gap-3 text-muted" role="status" {
                    span class="inline-flex items-center justify-center shrink-0 text-brand text-3xl animate-spin" style="width:1.2em;height:1.2em" data-icon="spinner" {}
                    p class="text-sm font-bold" { "Memeriksa sesi login..." }
                }
            }
            div data-home-login="" class="hidden" {
                (login_screen("portal", "monitor_cs", false))
            }
        }
    };
    page_with_scripts("", "", body, &["/static/js/login.js"])
}

pub fn ticket_status(token: &str) -> Markup {
    let body = html! {
        div class="relative min-h-dvh overflow-x-hidden bg-[#f6f6ff] text-[#0f052c] tabular-nums" data-ticket-status="" data-token=(token) {
            div aria-hidden="true" class="pointer-events-none fixed -left-56 -top-72 h-[520px] w-[520px] rounded-full sm:h-[640px] sm:w-[640px]" style="background: radial-gradient(circle, rgba(146,128,238,0.20) 0%, rgba(146,128,238,0.08) 38%, rgba(146,128,238,0) 72%)" {}
            div aria-hidden="true" class="pointer-events-none fixed -bottom-64 -right-56 h-[540px] w-[540px] rounded-full sm:h-[660px] sm:w-[660px]" style="background: radial-gradient(circle, rgba(225,193,98,0.18) 0%, rgba(225,193,98,0.07) 38%, rgba(225,193,98,0) 72%)" {}
            header class="sticky top-0 z-20 h-16 border-b border-white/60 bg-white/35 backdrop-blur-xl" {
                div class="mx-auto flex h-full w-full max-w-lg items-center justify-between gap-3 px-4 sm:px-6 md:max-w-3xl lg:max-w-4xl lg:px-8" {
                    div class="flex items-center gap-2.5" {
                        img src="/logo-rei-2.webp?v=985a0628" alt="Logo Raja Emas Indonesia" class="h-9 w-9 shrink-0 object-contain" {}
                        span class="translate-y-[1px] text-[15px] font-bold tracking-[0.01em] text-[#966E0E] whitespace-nowrap" style="font-family: var(--font-open-sans), 'Open Sans', ui-sans-serif, system-ui, sans-serif" { "RAJA EMAS INDONESIA" }
                    }
                    div data-ts-conn="" {
                        span class="inline-flex items-center gap-2 rounded-full px-3 py-1.5 text-[11px] font-extrabold bg-amber-50 text-amber-700" {
                            span class="h-1.5 w-1.5 rounded-full bg-amber-500" {}
                            span { "Menghubungkan" }
                        }
                    }
                }
            }
            main class="relative z-10 mx-auto flex w-full max-w-lg flex-col gap-4 px-4 pb-10 pt-5 sm:gap-5 sm:px-6 sm:pt-7 md:max-w-3xl lg:max-w-4xl lg:px-8" {
                div {
                    h1 class="text-[22px] font-bold leading-tight text-[#371f76] sm:text-2xl" { "Pantau antrian" }
                    div data-ts-branch="" {}
                }
                div data-ts-stepper="" {}
                div data-ts-body="" {
                    div class="rounded-3xl border border-white/85 bg-white/65 backdrop-blur-2xl shadow-[0_12px_40px_rgba(15,5,44,0.06),inset_0_1px_0_rgba(255,255,255,0.9)] p-6" {
                        div class="flex min-h-48 flex-col items-center justify-center gap-3 text-muted" role="status" {
                            span class="inline-flex items-center justify-center shrink-0 text-brand text-3xl animate-spin" style="width:1.2em;height:1.2em" data-icon="spinner" {}
                            p class="text-sm font-bold" { "Mencari tiket Anda..." }
                        }
                    }
                }
            }
            div data-ts-modal="" {}
        }
    };
    page_with_scripts(
        "Status Antrian",
        "Pantau posisi, estimasi waktu, dan status tiket antrian Anda secara langsung.",
        body,
        &["/static/js/ticket-status.js"],
    )
}

pub fn ticket_rating(token: &str) -> Markup {
    let body = public_shell(
        html! {
            div class="public-pattern" {
                div class="mx-auto max-w-2xl px-4 py-10 sm:px-6 sm:py-14" {
                    div data-rating-root="" data-token=(token) {
                        section class="rounded-2xl border border-line bg-white shadow-[0_12px_40px_-24px_rgba(15,5,44,0.28)]" {
                            div class="flex min-h-48 flex-col items-center justify-center gap-3 text-muted" role="status" {
                                span class="inline-flex items-center justify-center shrink-0 text-brand text-3xl animate-spin" style="width:1.2em;height:1.2em" data-icon="spinner" {}
                                p class="text-sm font-bold" { "Memuat halaman penilaian..." }
                            }
                        }
                    }
                }
            }
        },
        "/r/token",
        false,
        false,
        true,
    );
    page_with_scripts(
        "Penilaian Pelayanan",
        "Berikan penilaian pelayanan Raja Emas Indonesia.",
        body,
        &["/static/js/ticket-rating.js"],
    )
}

pub fn not_found() -> Markup {
    let body = html! {
        main class="public-pattern flex min-h-dvh items-center justify-center px-4 py-12" {
            div class="w-full max-w-xl rounded-3xl border border-line bg-white p-4 shadow-xl sm:p-8" {
                div class="flex min-h-52 flex-col items-center justify-center px-6 py-10 text-center" {
                    span class="mb-4 flex h-14 w-14 items-center justify-center rounded-2xl bg-brand-soft text-xl text-brand" data-icon="route" {}
                    h3 class="font-extrabold text-ink" { "Halaman tidak ditemukan" }
                    p class="mt-1 max-w-md text-sm leading-relaxed text-muted" { "Tautan mungkin telah berubah atau tiket sudah tidak tersedia. Kembali ke beranda untuk memulai layanan." }
                    div class="mt-5" {
                        a href="/" class="inline-flex items-center justify-center font-extrabold transition focus-visible:outline-none focus-visible:ring-4 focus-visible:ring-brand/20 bg-brand text-white shadow-sm shadow-brand/20 hover:bg-brand-dark min-h-11 gap-2 rounded-xl px-4 text-sm" {
                            span data-icon="building" {}
                            "Kembali ke beranda"
                        }
                    }
                }
            }
        }
    };
    page_with_scripts("Halaman Tidak Ditemukan", "", body, &[])
}

pub fn manifest_json() -> &'static str {
    r##"{"name":"Antrian REI — Raja Emas Indonesia","short_name":"Antrian REI","description":"Sistem antrian Raja Emas Indonesia untuk kiosk, counter, layar TV, dan pantauan antrian.","start_url":"/","display":"standalone","background_color":"#f6f6ff","theme_color":"#371f76","icons":[{"src":"/logo-rei-2.webp?v=985a0628","sizes":"512x512","type":"image/webp"}]}"##
}

pub async fn robots_txt() -> impl axum::response::IntoResponse {
    (
        [(
            axum::http::header::CONTENT_TYPE,
            "text/plain; charset=utf-8",
        )],
        "User-agent: *\nDisallow: /admin\nDisallow: /superadmin\nDisallow: /loket\nDisallow: /api/\n",
    )
}

pub async fn manifest() -> impl axum::response::IntoResponse {
    (
        [(
            axum::http::header::CONTENT_TYPE,
            "application/manifest+json",
        )],
        manifest_json(),
    )
}

pub async fn not_found_handler() -> axum::response::Response {
    use axum::response::IntoResponse;
    let html = crate::ui::layout::page_with_scripts("Halaman Tidak Ditemukan", "", not_found(), &[]).into_string();
    (
        axum::http::StatusCode::NOT_FOUND,
        [(axum::http::header::CONTENT_TYPE, "text/html; charset=utf-8")],
        html,
    )
        .into_response()
}

fn device_gate_page(label: &str, page_title: &str, description: &str, script: &str) -> Markup {
    let body = html! {
        div data-device-gate="" data-gate-label=(label) {
            div data-gate-checking="" class="flex min-h-dvh items-center justify-center bg-[#f6f6ff] px-4" {
                div class="flex min-h-48 flex-col items-center justify-center gap-3 text-muted" role="status" {
                    span class="inline-flex items-center justify-center shrink-0 text-brand text-3xl animate-spin" style="width:1.2em;height:1.2em" data-icon="spinner" {}
                    p class="text-sm font-bold" { "Memeriksa sesi " (label) "..." }
                }
            }
            div data-gate-login="" class="hidden" {
                (login_screen("portal", "local", false))
            }
            div data-gate-setup="" class="hidden flex min-h-dvh items-center justify-center bg-[#f6f6ff] px-4" {
                div class="flex min-h-48 flex-col items-center justify-center gap-3 text-muted" role="status" {
                    span class="inline-flex items-center justify-center shrink-0 text-brand text-3xl animate-spin" style="width:1.2em;height:1.2em" data-icon="spinner" {}
                    p class="text-sm font-bold" { "Menyiapkan cabang " (label) "..." }
                }
            }
            div data-gate-nobranch="" class="hidden min-h-dvh items-center justify-center bg-[#f6f6ff] px-4" {
                div class="w-full max-w-md space-y-4 rounded-2xl border border-line bg-white p-6 shadow-sm" {
                    div role="alert" class="flex gap-3 rounded-xl border border-red-100 bg-red-50 px-4 py-3 text-sm text-red-800" {
                        span data-icon="warning" data-icon-class="mt-0.5 shrink-0" {}
                        div class="min-w-0" {
                            p class="font-extrabold" { "Cabang belum ditugaskan" }
                            div class="mt-0.5 leading-relaxed" { "Akun Anda belum terhubung ke cabang mana pun. Hubungi administrator untuk membuka akses " (label) "." }
                        }
                    }
                    button type="button" data-gate-logout="" class="inline-flex items-center justify-center font-extrabold transition focus-visible:outline-none focus-visible:ring-4 focus-visible:ring-brand/20 border border-line bg-white text-ink hover:border-brand/40 hover:bg-brand-soft/50 min-h-11 gap-2 rounded-xl px-4 text-sm w-full" { "Keluar" }
                }
            }
            div data-gate-app="" class="hidden" {}
        }
    };
    page_with_scripts(page_title, description, body, &[script])
}

pub fn kiosk() -> Markup {
    device_gate_page(
        "Kiosk",
        "Kiosk Antrian",
        "Ambil nomor antrian Raja Emas Indonesia.",
        "/static/js/kiosk.js",
    )
}

pub fn tv() -> Markup {
    device_gate_page(
        "TV Display",
        "Layar TV Display",
        "Display antrian Raja Emas Indonesia.",
        "/static/js/tv.js?v=20261217e",
    )
}
