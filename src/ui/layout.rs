use maud::{DOCTYPE, Markup, html};

pub const DEFAULT_TITLE: &str = "Antrian REI — Raja Emas Indonesia";
pub const DEFAULT_DESCRIPTION: &str =
    "Layanan antrian Raja Emas Indonesia untuk kiosk, booking, counter, dan TV.";

fn build_id() -> String {
    option_env!("NEXT_PUBLIC_BUILD_ID").unwrap_or("dev").to_string()
}

pub fn top_loader() -> Markup {
    html! {
        div data-top-loader="" aria-hidden="true" class="pointer-events-none fixed inset-x-0 top-0 z-[9999] h-[3px] transition-opacity duration-200" style="opacity: 0" {
            div class="h-full transition-[width] duration-200 ease-out" style="width: 0%; background: linear-gradient(90deg, #371f76 0%, #d4af37 65%, #f5d76e 100%); box-shadow: 0 0 8px rgba(212, 175, 55, 0.75);" {}
        }
    }
}

pub fn page_with_scripts(title: &str, description: &str, body: Markup, scripts: &[&str]) -> Markup {
    let full_title = if title.is_empty() {
        DEFAULT_TITLE.to_string()
    } else {
        format!("{title} | Antrian REI")
    };
    let desc = if description.is_empty() { DEFAULT_DESCRIPTION } else { description };
    html! {
        (DOCTYPE)
        html lang="id" class="__variable_7776a5 __variable_67b45a" data-scroll-behavior="smooth" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                link rel="preload" href="/_next/static/media/e807dee2426166ad-s.p.woff2" "as"="font" crossorigin="" type="font/woff2";
                link rel="preload" href="/_next/static/media/ee40bb094c99a29a-s.p.woff2" "as"="font" crossorigin="" type="font/woff2";
                link rel="stylesheet" href="/_next/static/css/3c36ba6948988517.css?v=20261217b" data-precedence="next";
                link rel="stylesheet" href="/_next/static/css/7a8715b51b024d74.css?v=20261217b" data-precedence="next";
                meta name="theme-color" content="#371f76";
                title { (full_title) }
                meta name="description" content=(desc);
                meta name="application-name" content="Antrian REI";
                link rel="manifest" href="/manifest.webmanifest";
                meta name="robots" content="noindex, nofollow";
                link rel="shortcut icon" href="/logo-rei-2.webp?v=985a0628";
                link rel="icon" href="/logo-rei-2.webp?v=985a0628";
                link rel="apple-touch-icon" href="/logo-rei-2.webp?v=985a0628";
                meta name="rei-build-id" content=(build_id());
                script src="/static/js/icons.js?v=20261217c" defer {}
                script src="/static/js/ui.js?v=20261217c" defer {}
                script src="/static/js/gate.js?v=20261217c" defer {}
                @for src in scripts {
                    script src=(src) defer {}
                }
            }
            body class="min-h-dvh antialiased" {
                (top_loader())
                (body)
            }
        }
    }
}
