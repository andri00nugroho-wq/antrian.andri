use maud::{Markup, html};

use super::icons::{icon, icon_markup};

pub fn brand_mark(class: &str) -> Markup {
    html! {
        span class={ "relative flex shrink-0 items-center justify-center overflow-hidden rounded-xl bg-[#0f052c]/65 backdrop-blur-sm " (class) } {
            img src="/logo-rei-2.webp?v=985a0628" alt="Logo Raja Emas Indonesia" class="object-contain p-1" {}
        }
    }
}

pub fn brand_logo(class: &str) -> Markup {
    html! {
        img src="/logo-rei.webp?v=bf94d81e" alt="Raja Emas Indonesia" width="240" height="51" sizes="240px" class={ "h-auto w-full max-w-60 " (class) } {}
    }
}

pub fn brand(inverse: bool, linked: bool) -> Markup {
    let content = html! {
        (brand_mark("h-11 w-11 transition group-hover:-rotate-3"))
        span {
            span class={ "block text-lg font-black leading-none tracking-tight " (if inverse { "text-white" } else { "text-ink" }) } {
                "Antrian" span class="text-gold-dark" { "." }
            }
            span class={ "mt-1 block text-[9px] font-extrabold uppercase tracking-[0.22em] " (if inverse { "text-slate-300" } else { "text-muted" }) } {
                "Raja Emas Indonesia"
            }
        }
    };
    if !linked {
        return html! {
            div class={ "inline-flex items-center gap-3 rounded-xl " (if inverse { "text-white" } else { "" }) } { (content) }
        };
    }
    html! {
        a href="/" class={ "group inline-flex items-center gap-3 rounded-xl focus-visible:outline-none focus-visible:ring-4 focus-visible:ring-gold/30 " (if inverse { "text-white" } else { "" }) } aria-label="Antrian Raja Emas Indonesia, kembali ke beranda" {
            (content)
        }
    }
}

pub fn public_header(kiosk_mode: bool, booking_mode: bool, tracking_mode: bool, pathname: &str) -> Markup {
    let hide_nav = kiosk_mode || booking_mode || tracking_mode;
    let header_class = if kiosk_mode {
        "backdrop-blur-xl kiosk-public-header border-b border-white/10 bg-[#140833]/90 text-white"
    } else if booking_mode {
        "backdrop-blur-xl sticky top-0 z-50 border-b border-purple-100/70 bg-white/95"
    } else {
        "backdrop-blur-xl sticky top-0 z-50 border-b border-white/70 bg-[#f6f6ff]/90"
    };
    let nav_items = [
        ("/", "Beranda", "building"),
        ("/kiosk", "Kiosk Cabang", "ticket"),
        ("/loket", "Counter Layanan", "desktop"),
        ("/tv", "Layar TV Display", "chart"),
    ];
    html! {
        header class=(header_class) {
            div class="mx-auto flex h-[76px] max-w-7xl items-center justify-between gap-4 px-4 sm:px-6 lg:px-8" {
                (brand(kiosk_mode, !tracking_mode))
                @if !hide_nav {
                    nav class="hidden items-center gap-1 lg:flex" aria-label="Navigasi utama" {
                        @for (href, label, _ic) in nav_items {
                            a href=(href) class={ "inline-flex min-h-10 items-center gap-1.5 rounded-xl px-3 text-[13px] font-extrabold transition focus-visible:outline-none focus-visible:ring-4 focus-visible:ring-brand/20 " (if pathname == href { "bg-brand-soft text-brand-dark" } else { "text-muted hover:bg-slate-100 hover:text-ink" }) } {
                                (label)
                            }
                        }
                    }
                    div class="hidden items-center gap-2.5 lg:flex" {
                        span class="inline-flex items-center gap-1.5 rounded-full border border-emerald-200 bg-emerald-50 px-3 py-1.5 text-[11px] font-extrabold text-emerald-700" {
                            span class="h-2 w-2 rounded-full bg-emerald-500" {}
                            "Semua Aktif"
                        }
                        a href="/admin" class="inline-flex min-h-10 items-center gap-2 rounded-xl bg-navy px-4 text-xs font-black uppercase tracking-wider text-white shadow-sm transition hover:bg-brand-dark focus-visible:outline-none focus-visible:ring-4 focus-visible:ring-brand/20" {
                            (icon("user"))
                            "Portal Petugas"
                        }
                    }
                    button type="button" data-mobile-menu-toggle="" class="inline-flex h-11 w-11 items-center justify-center rounded-xl border border-line bg-white text-ink focus-visible:outline-none focus-visible:ring-4 focus-visible:ring-brand/20 lg:hidden" aria-expanded="false" aria-controls="mobile-navigation" aria-label="Buka menu" {
                        (icon_markup("bars", "", "lg", false, None))
                    }
                }
            }
            @if !hide_nav {
                nav id="mobile-navigation" data-mobile-menu="" class="hidden border-t border-line bg-white px-4 py-3 lg:hidden" aria-label="Navigasi seluler" {
                    @for (href, label, ic) in nav_items {
                        a href=(href) class={ "flex min-h-12 items-center gap-3 rounded-xl px-3 text-sm font-extrabold " (if pathname == href { "bg-brand-soft text-brand-dark" } else { "text-ink" }) } {
                            (icon(ic))
                            (label)
                        }
                    }
                    a href="/admin" class="flex min-h-12 items-center gap-3 rounded-xl px-3 text-sm font-extrabold text-ink" {
                        (icon("user"))
                        "Portal Petugas"
                    }
                }
            }
        }
    }
}

pub fn public_footer(booking_mode: bool, tracking_mode: bool) -> Markup {
    let hide_links = booking_mode || tracking_mode;
    html! {
        footer class={ "border-t bg-white " (if booking_mode { "border-purple-100/70" } else { "border-line" }) } {
            div class={ "mx-auto flex max-w-7xl flex-col gap-4 px-4 py-6 text-xs font-semibold text-muted sm:px-6 md:flex-row md:items-center lg:px-8 " (if hide_links { "items-center justify-center text-center md:justify-center" } else { "md:justify-between" }) } {
                div class="flex items-center gap-3" {
                    (brand_mark("h-8 w-8 rounded-lg"))
                    p {
                        "© 2026 " span class="font-black text-[#1E1035]" { "Raja Emas Indonesia" } " · Seluruh hak cipta dilindungi."
                    }
                }
                @if !hide_links {
                    div class="flex flex-wrap items-center gap-5" {
                        span class="inline-flex items-center gap-1.5 font-extrabold text-emerald-700" {
                            span class="h-2 w-2 rounded-full bg-emerald-500" {}
                            "Sistem Antrian Berjalan Normal"
                        }
                        a href="/kiosk" class="hover:text-brand" { "Kiosk Antrian" }
                        a href="/admin" class="hover:text-brand" { "Portal Cabang" }
                    }
                }
            }
        }
    }
}

pub fn public_shell(inner: Markup, pathname: &str, kiosk_mode: bool, booking_mode: bool, tracking_mode: bool) -> Markup {
    html! {
        div class={ "flex min-h-dvh flex-col " (if kiosk_mode { "kiosk-shell" } else { "" }) } {
            a href="#main-content" class="skip-link" { "Lewati ke konten utama" }
            (public_header(kiosk_mode, booking_mode, tracking_mode, pathname))
            main id="main-content" class={ "flex-1 " (if kiosk_mode { "kiosk-main" } else { "" }) } {
                (inner)
            }
            @if !kiosk_mode {
                (public_footer(booking_mode, tracking_mode))
            }
        }
    }
}

fn login_copy(mode: &str) -> (&'static str, &'static str, &'static str, &'static str, &'static str) {
    match mode {
        "counter" => (
            "Layanan Pemanggilan",
            "Antrian, cepat & tertib.",
            "Panel kerja petugas untuk memanggil pelanggan, memantau daftar tunggu, dan mencatat hasil layanan dengan mudah.",
            "Masuk ke Counter",
            "Panel Counter Siap Digunakan",
        ),
        "superadmin" => (
            "Portal Superadmin",
            "Layanan & Antrian.",
            "Portal terintegrasi Raja Emas Indonesia untuk memantau antrian cabang, laporan harian, manajemen tiket, dan operasional staf.",
            "Masuk Superadmin",
            "Sistem Online & Siap Digunakan",
        ),
        _ => (
            "Sistem Manajemen",
            "Layanan & Antrian.",
            "Portal terintegrasi Raja Emas Indonesia untuk memantau antrian cabang, laporan harian, manajemen tiket, dan operasional staf.",
            "Masuk",
            "Sistem Online & Siap Digunakan",
        ),
    }
}

pub fn login_screen(mode: &str, auth_method: &str, show_tabs: bool) -> Markup {
    let (title, subtitle, _hero_desc, submit_label, hero_footer) = login_copy(mode);
    let (desc, placeholder_email, label_email, label_pass, placeholder_pass) = match (auth_method, mode) {
        ("monitor_cs", "counter") => (
            "Masuk dengan Username & PIN Monitoring CS untuk mengelola antrian pada counter Anda.",
            "Masukkan username Monitoring CS",
            "Username",
            "PIN",
            "Masukkan PIN Monitoring CS",
        ),
        ("monitor_cs", _) => (
            "Masuk dengan Username & PIN Monitoring CS untuk mengakses dashboard cabang atau loket.",
            "Masukkan username Monitoring CS",
            "Username",
            "PIN",
            "Masukkan PIN Monitoring CS",
        ),
        (_, "superadmin") => (
            "Masukkan email dan kata sandi Superadmin untuk mengelola seluruh cabang dan pengaturan sistem.",
            "nama@rajaemasindonesia.co.id",
            "Email Address",
            "Password",
            "Masukkan kata sandi",
        ),
        _ => (
            "Masuk dengan Username & PIN Monitoring CS untuk mengakses dashboard cabang atau loket.",
            "nama@rajaemasindonesia.co.id",
            "Email Address",
            "Password",
            "Masukkan kata sandi",
        ),
    };
    let email_type = if auth_method == "monitor_cs" { "text" } else { "email" };
    let is_mcs = auth_method == "monitor_cs";
    html! {
        main data-login-screen="" data-login-mode=(mode) data-auth-method=(auth_method) class="grid min-h-dvh w-full md:grid-cols-[52%_48%]" {
            section class="relative hidden min-h-dvh flex-col justify-between overflow-hidden bg-[#160c3d] p-8 text-white md:flex lg:p-12 xl:p-16" style="background-image: linear-gradient(180deg, rgba(21,12,61,0.45) 0%, rgba(18,7,49,0.48) 45%, rgba(13,4,38,0.9) 100%), url('/login-background-685055ff3366.webp'); background-size: cover; background-position: center;" {
                div aria-hidden="true" class="absolute inset-0 bg-[radial-gradient(circle_at_78%_18%,rgba(228,187,75,0.16),transparent_18rem),linear-gradient(125deg,rgba(49,33,125,0.42),transparent_55%)]" {}
                div class="relative flex items-start justify-between" {
                    (brand_logo("w-[210px] max-w-[210px] brightness-0 invert"))
                }
                div class="relative max-w-xl pb-4 lg:pb-10" {
                    h1 class="text-[clamp(2rem,3vw,3.5rem)] font-black leading-[0.98] tracking-tight" {
                        (title)
                        span class="mt-2 block text-[#f5bd24]" { (subtitle) }
                    }
                    p class="mt-6 max-w-lg text-sm font-semibold leading-relaxed text-white/80 lg:text-base" {
                        @if mode == "counter" {
                            "Panel kerja petugas untuk memanggil pelanggan, memantau daftar tunggu, dan mencatat hasil layanan dengan mudah."
                        } else {
                            "Portal terintegrasi Raja Emas Indonesia untuk memantau antrian cabang, laporan harian, manajemen tiket, dan operasional staf."
                        }
                    }
                    div class="mt-7 inline-flex items-center gap-2.5 text-sm font-bold text-white/85" {
                        span class="h-2.5 w-2.5 rounded-full bg-emerald-400 shadow-[0_0_14px_rgba(52,211,153,0.9)]" {}
                        (hero_footer)
                    }
                }
            }
            section class="flex min-h-dvh items-center justify-center bg-[#f7f7fb] px-5 py-8 sm:px-10 md:px-8 lg:px-12" {
                div class="w-full max-w-[430px]" {
                    div class="mb-8 flex items-center gap-3 md:hidden" {
                        (brand_mark("h-12 w-12 rounded-2xl"))
                        div {
                            p class="text-lg font-black text-ink" { "Antrian REI" }
                            p class="text-[10px] font-extrabold uppercase tracking-[0.18em] text-muted" { "Raja Emas Indonesia" }
                        }
                    }
                    div class="rounded-2xl border border-[#d9d6e4] bg-white px-6 py-7 shadow-[0_18px_45px_-28px_rgba(26,12,70,0.35)] sm:px-8 sm:py-8" {
                        h2 class="text-[2rem] font-black tracking-tight text-ink" { "Login" }
                        p class="mt-1 text-xs leading-relaxed text-muted" data-login-desc="" { (desc) }
                        @if show_tabs {
                            div class="mt-5 grid grid-cols-2 gap-1.5 rounded-xl bg-[#f1eff8] p-1" role="tablist" aria-label="Metode login" {
                                button type="button" role="tab" data-auth-tab="monitor_cs" aria-selected=(if is_mcs { "true" } else { "false" }) class={ "rounded-lg px-3 py-2 text-xs font-extrabold transition " (if is_mcs { "bg-white text-brand shadow-sm" } else { "text-muted hover:text-ink" }) } {
                                    "Username & PIN"
                                }
                                button type="button" role="tab" data-auth-tab="local" aria-selected=(if !is_mcs { "true" } else { "false" }) class={ "rounded-lg px-3 py-2 text-xs font-extrabold transition " (if !is_mcs { "bg-white text-brand shadow-sm" } else { "text-muted hover:text-ink" }) } {
                                    "Superadmin (Email)"
                                }
                            }
                        }
                        form data-login-form="" class="mt-5 space-y-5" novalidate="" {
                            div class="space-y-2" {
                                label for={ (mode) "-login-email" } class="flex items-center gap-1 text-sm font-extrabold text-ink" {
                                    span data-login-email-label="" { (label_email) }
                                    span class="text-red-500" aria-hidden="true" { "*" }
                                }
                                input data-login-email="" id={ (mode) "-login-email" } type=(email_type) placeholder=(placeholder_email) autocomplete="username" required="" class="form-control" {}
                            }
                            div {
                                div class="mb-2 flex items-center justify-between" {
                                    label for={ (mode) "-login-password" } class="text-sm font-extrabold text-ink" {
                                        span data-login-pass-label="" { (label_pass) }
                                    }
                                    @if !is_mcs {
                                        span class="text-xs font-extrabold text-brand" data-login-forgot="" { "Lupa password?" }
                                    }
                                }
                                div class="relative" {
                                    input data-login-password="" id={ (mode) "-login-password" } type="password" placeholder=(placeholder_pass) autocomplete="current-password" inputmode=(if is_mcs { "numeric" } else { "text" }) class="form-control pr-24" required="" {}
                                    button type="button" data-login-toggle="" class="absolute right-3 top-1/2 -translate-y-1/2 rounded-md px-2 py-1 text-xs font-extrabold text-brand" aria-label="Tampilkan" { "Tampilkan" }
                                }
                            }
                            div data-login-error="" class="hidden" {}
                            button data-login-submit="" type="submit" class={ "inline-flex items-center justify-center font-extrabold transition focus-visible:outline-none focus-visible:ring-4 focus-visible:ring-brand/20 disabled:pointer-events-none disabled:opacity-50 bg-brand text-white shadow-sm shadow-brand/20 hover:bg-brand-dark min-h-13 gap-2.5 rounded-xl px-6 text-base mt-1 w-full" } {
                                span data-login-submit-icon="" { (icon("lock")) }
                                span data-login-submit-label="" { (submit_label) }
                            }
                        }
                        p class="mt-5 text-center text-[11px] leading-relaxed text-muted" {
                            "Mengalami kendala login? Hubungi Tim IT Raja Emas."
                        }
                    }
                    p class="mt-5 text-center text-[11px] text-muted md:hidden" { "© 2026 Raja Emas Indonesia" }
                }
            }
        }
    }
}
