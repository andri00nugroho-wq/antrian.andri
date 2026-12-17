use maud::{Markup, html};

use crate::ui::icons::icon_markup;
use crate::ui::layout::page_with_scripts;

fn admin_body() -> Markup {
    html! {
        div data-admin-root="" {
            main class="dark-grid flex min-h-dvh items-center justify-center px-4" data-admin-checking="" {
                div class="flex min-h-48 flex-col items-center justify-center gap-3 text-muted" role="status" {
                    (icon_markup("spinner", "text-brand", "xl", true, None))
                    p class="text-sm font-bold" { "Memeriksa sesi administrator..." }
                }
            }
        }
    }
}

pub fn admin() -> Markup {
    page_with_scripts(
        "Admin Cabang · Antrian REI",
        "",
        admin_body(),
        &["/static/js/admin-common.js", "/static/js/admin.js"],
    )
}
