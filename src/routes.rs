use axum::{
    Router,
    routing::{get, patch, post},
};

use crate::state::AppState;

pub mod admin;
pub mod auth;
pub mod common;
pub mod counters;
pub mod external;
pub mod kiosk;
pub mod media;
pub mod misc;
pub mod superadmin;
pub mod tickets;

pub fn router() -> Router<AppState> {
    Router::new()
        // ui pages
        .route("/", get(home_handler))
        .route("/t/{token}", get(ticket_status_handler))
        .route("/antrian/{token}", get(ticket_status_handler))
        .route("/r/{token}", get(ticket_rating_handler))
        .route("/kiosk", get(kiosk_handler))
        .route("/tv", get(tv_handler))
        .route("/loket", get(loket_handler))
        .route("/admin", get(admin_handler))
        .route("/admin/tiket", get(admin_handler))
        .route("/admin/tickets", get(admin_tickets_redirect))
        .route("/admin/layanan", get(admin_handler))
        .route("/admin/loket", get(admin_handler))
        .route("/admin/staf", get(admin_handler))
        .route("/admin/pelanggan", get(admin_handler))
        .route("/admin/harga", get(admin_handler))
        .route("/admin/pengaturan", get(admin_handler))
        .route("/superadmin", get(superadmin_handler))
        .route("/superadmin/harga", get(superadmin_handler))
        .route("/superadmin/cabang", get(superadmin_handler))
        .route("/superadmin/counter", get(superadmin_handler))
        .route("/superadmin/layanan", get(superadmin_handler))
        .route("/superadmin/pengguna", get(superadmin_handler))
        .route("/superadmin/antrian", get(superadmin_handler))
        .route("/superadmin/aktivitas", get(superadmin_handler))
        .route("/superadmin/webhooks", get(superadmin_handler))
        .route("/superadmin/pelanggan", get(superadmin_handler))
        .route("/superadmin/crm-customers", get(superadmin_handler))
        .route("/superadmin/api", get(superadmin_handler))
        .route("/superadmin/pengaturan", get(superadmin_handler))
        .route("/robots.txt", get(crate::ui::pages::public::robots_txt))
        .route("/manifest.webmanifest", get(crate::ui::pages::public::manifest))
        .route("/build-id", get(build_id_handler))
        .route("/_next/static/{*path}", get(crate::ui::serve_static))
        .route("/static/{*path}", get(crate::ui::serve_asset_path))
        .route("/favicon.ico", get(crate::ui::serve_root_asset))
        .route("/logo-rei.webp", get(crate::ui::serve_root_asset))
        .route("/logo-rei-2.webp", get(crate::ui::serve_root_asset))
        .route("/emas-rei.webp", get(crate::ui::serve_root_asset))
        .route("/kiosk-emas.webp", get(crate::ui::serve_root_asset))
        .route("/loket-ticket.webp", get(crate::ui::serve_root_asset))
        .route("/login-background-685055ff3366.webp", get(crate::ui::serve_root_asset))
        // health
        .route("/api/health", get(misc::health))
        .route("/healthz", get(misc::health))
        // auth
        .route("/api/auth/login", post(auth::login))
        .route("/api/auth/staff-login", post(auth::staff_login))
        .route("/api/auth/me", get(auth::me))
        .route("/api/auth/change-password", post(auth::change_password))
        // kiosk
        .route("/api/kiosk/customer-lookup", get(kiosk::customer_lookup))
        .route("/api/kiosk/tickets", post(kiosk::create_kiosk_ticket))
        // tickets
        .route("/api/tickets/backup", post(tickets::backup_ticket))
        .route("/api/tickets/{id}", get(tickets::get_ticket_public))
        .route("/api/tickets/{id}/cancel", post(tickets::cancel_ticket_public))
        .route("/api/tickets/{id}/rating", get(tickets::survey_page))
        .route("/api/tickets/{id}/survey", post(tickets::submit_survey))
        .route("/api/tickets/{id}/recall", post(counters::recall_ticket))
        .route("/api/tickets/{id}/skip", post(counters::skip_ticket))
        .route("/api/tickets/{id}/start", post(counters::start_ticket))
        .route("/api/tickets/{id}/finish", post(counters::finish_ticket))
        .route("/api/tickets/{id}/cancel-service", post(counters::cancel_service_ticket))
        // counters
        .route("/api/counters/mine", get(counters::mine))
        .route("/api/counters/{counter_id}/pause", post(counters::pause_counter))
        .route("/api/counters/{counter_id}/call-next", post(counters::call_next))
        .route("/api/counters/tickets/{ticket_id}/crm-status", get(counters::crm_status))
        // display
        .route("/api/display", get(misc::display))
        .route("/api/display/video-playback", post(misc::video_playback))
        .route("/api/display/tts", get(misc::display_tts))
        // prices
        .route("/api/prices", get(misc::prices))
        .route("/api/prices/history", get(misc::price_history))
        .route("/api/prices/lm-rei", get(misc::lm_rei_prices))
        // public
        .route("/api/public/branches", get(misc::public_branches))
        // reports
        .route("/api/reports/daily", get(misc::get_daily_report))
        .route("/api/reports/busy-hours", get(misc::get_busy_hours))
        .route("/api/admin/dashboard", get(misc::admin_dashboard))
        // webhooks
        .route("/api/webhooks/dial-id", post(misc::webhook_dial_id))
        .route("/api/webhooks/monitor-cs", post(misc::webhook_monitor_cs))
        // realtime
        .route("/api/realtime/ticket", post(misc::websocket_ticket))
        .route("/ws/{channel}", get(crate::ws::ws_channel_handler))
        // media
        .route("/api/admin/media", post(media::upload_admin_media))
        .route("/api/superadmin/media", post(media::upload_superadmin_media))
        .route("/api/media/{filename}", get(media::serve_media))
        // admin services
        .route("/api/admin/services", get(admin::list_services).post(admin::create_service))
        .route(
            "/api/admin/services/{service_id}",
            patch(admin::update_service).delete(admin::delete_service),
        )
        // admin counters
        .route("/api/admin/counters", get(admin::list_counters).post(admin::create_counter))
        .route("/api/admin/counters/source", get(admin::counter_source))
        .route(
            "/api/admin/counters/{counter_id}",
            patch(admin::update_counter).delete(admin::delete_counter),
        )
        // admin staff
        .route("/api/admin/staff", get(admin::list_staff).post(admin::create_staff))
        .route("/api/admin/staff-directory", get(admin::staff_directory))
        .route(
            "/api/admin/staff/{user_id}",
            patch(admin::update_staff).delete(admin::delete_staff),
        )
        // admin jobs/settings/tickets
        .route("/api/admin/jobs", get(admin::list_jobs))
        .route("/api/admin/jobs/{job_id}/retry", post(admin::retry_job))
        .route("/api/admin/settings", get(admin::get_admin_settings).put(admin::update_admin_settings))
        .route("/api/admin/tickets", get(admin::list_tickets))
        .route("/api/admin/tickets/{ticket_id}/xrf", patch(admin::update_xrf))
        // superadmin
        .route("/api/superadmin/dashboard", get(superadmin::dashboard))
        .route("/api/superadmin/branches", get(superadmin::list_branches).post(superadmin::create_branch))
        .route("/api/superadmin/branches/{branch_id}", patch(superadmin::update_branch))
        .route("/api/superadmin/branches/{branch_id}/traffic", get(superadmin::branch_traffic))
        .route("/api/superadmin/branches/{branch_id}/sync-staff", post(superadmin::sync_branch_staff))
        .route(
            "/api/superadmin/branches/{branch_id}/services",
            get(superadmin::list_branch_services).post(superadmin::create_branch_service),
        )
        .route("/api/superadmin/rei-branches", get(superadmin::list_rei_branches))
        .route("/api/superadmin/branch-onboarding", post(superadmin::onboard_branch_admin))
        .route("/api/superadmin/tickets", get(superadmin::list_global_tickets))
        .route("/api/superadmin/tickets/bulk-delete", post(superadmin::bulk_delete_global_tickets))
        .route(
            "/api/superadmin/tickets/{ticket_id}",
            get(superadmin::get_global_ticket).delete(superadmin::delete_global_ticket),
        )
        .route("/api/superadmin/activity", get(superadmin::list_activity))
        .route("/api/superadmin/webhooks/dial-id", get(superadmin::list_dial_id_webhooks))
        .route("/api/superadmin/users", get(superadmin::list_users).post(superadmin::create_user))
        .route(
            "/api/superadmin/users/{user_id}",
            patch(superadmin::update_user).delete(superadmin::delete_user),
        )
        .route("/api/superadmin/users/{user_id}/unblock-login", post(superadmin::unblock_user_login))
        .route("/api/superadmin/services/batch", post(superadmin::batch_create_services))
        .route(
            "/api/superadmin/services/{service_id}",
            patch(superadmin::update_service_super).delete(superadmin::delete_service_super),
        )
        .route("/api/superadmin/whatsapp-overview", get(superadmin::whatsapp_overview))
        .route("/api/superadmin/wa-templates", get(superadmin::get_wa_templates).put(superadmin::update_wa_templates))
        .route("/api/superadmin/tv-video", get(superadmin::get_tv_video).put(superadmin::update_tv_video))
        .route(
            "/api/superadmin/queue-automation",
            get(superadmin::get_queue_automation).put(superadmin::update_queue_automation),
        )
        .route(
            "/api/superadmin/customer-api-config",
            get(superadmin::get_customer_api_config).put(superadmin::update_customer_api_config),
        )
        .route("/api/superadmin/customers", get(superadmin::list_customers))
        .route("/api/superadmin/customers/bulk-delete", post(superadmin::bulk_delete_customers))
        .route("/api/superadmin/staff-directory", get(superadmin::list_staff_directory))
        .route("/api/superadmin/staff-directory/sync", post(superadmin::sync_staff_directory))
        .route("/api/superadmin/crm-customers", get(superadmin::list_crm_customers))
        // external
        .route("/api/external/customers", get(external::external_list_customers))
        .route("/api/external/staff", get(external::external_list_staff))
        .fallback(crate::ui::pages::public::not_found_handler)
}

async fn home_handler() -> axum::response::Html<String> {
    axum::response::Html(crate::ui::pages::public::home().into_string())
}

async fn ticket_status_handler(axum::extract::Path(token): axum::extract::Path<String>) -> axum::response::Html<String> {
    axum::response::Html(crate::ui::pages::public::ticket_status(&token).into_string())
}

async fn ticket_rating_handler(axum::extract::Path(token): axum::extract::Path<String>) -> axum::response::Html<String> {
    axum::response::Html(crate::ui::pages::public::ticket_rating(&token).into_string())
}

async fn kiosk_handler() -> axum::response::Html<String> {
    axum::response::Html(crate::ui::pages::public::kiosk().into_string())
}

async fn tv_handler() -> axum::response::Html<String> {
    axum::response::Html(crate::ui::pages::public::tv().into_string())
}

async fn loket_handler() -> axum::response::Html<String> {
    axum::response::Html(crate::ui::pages::loket::loket().into_string())
}

async fn admin_handler() -> axum::response::Html<String> {
    axum::response::Html(crate::ui::pages::admin::admin().into_string())
}

async fn superadmin_handler() -> axum::response::Html<String> {
    axum::response::Html(crate::ui::pages::superadmin::superadmin().into_string())
}

async fn admin_tickets_redirect() -> axum::response::Redirect {
    axum::response::Redirect::to("/admin/tiket")
}

async fn build_id_handler() -> axum::response::Response {
    use axum::response::IntoResponse;
    let id = option_env!("NEXT_PUBLIC_BUILD_ID").unwrap_or("dev");
    let mut resp = axum::Json(serde_json::json!({ "buildId": id })).into_response();
    resp.headers_mut().insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store, no-cache, must-revalidate, proxy-revalidate"),
    );
    resp
}

#[cfg(test)]
mod tests {
    #[test]
    fn router_builds_without_route_conflicts() {
        let _ = super::router();
    }
}
