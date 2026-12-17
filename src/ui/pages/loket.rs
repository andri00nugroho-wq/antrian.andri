use maud::{Markup, html};

use crate::ui::{
    components::login_screen,
    icons::{icon_markup},
    layout::page_with_scripts,
};

pub fn loket() -> Markup {
    let loader = html! {
        div class="dark-grid flex min-h-dvh items-center justify-center px-4" {
            div class="flex min-h-48 flex-col items-center justify-center gap-3 text-muted" role="status" {
                (icon_markup("spinner", "text-brand", "xl", true, None))
                p class="text-sm font-bold" { "Memeriksa sesi petugas..." }
            }
        }
    };
    let body = html! {
        div data-loket-root="" {
            div data-loket-checking="" { (loader) }
            div data-loket-login="" class="hidden" { (login_screen("counter", "monitor_cs", false)) }
            div data-loket-app="" class="hidden" {}
        }
    };
    page_with_scripts("", "", body, &["/static/js/loket.js"])
}
