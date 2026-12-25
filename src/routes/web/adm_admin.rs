use laravel::http::middleware::{Throttle, Timeout};
use laravel::prelude::*;

use crate::http::handlers::{adm, law};
use crate::http::middleware::{limit_secure_upload, secure_upload_csrf};

pub(super) fn routes(route: &mut Router) {
    adm_taxes_and_identity(route);
    adm_admin_routes(route);
    adm_admin_routes_2(route);
    adm_admin_routes_3(route);
    adm_admin_routes_4(route);
    lgpd_data_subject(route);
    adm_admin_routes_5(route);
    adm_admin_routes_6(route);
    adm_public_api_routes(route);
}

fn adm_taxes_and_identity(route: &mut Router) {
    // ADM (Administrativo) modules
    // Taxes (#72, ADR 0072)
    adm::taxes::routes(route);
    // Finance overview (#438)
    route.get("/erp/adm/financas", adm::finances::index);
    route.get("/adm/site-identity", adm::site_identity::show);
    route.get("/adm/whatsapp", adm::whatsapp::show);
    route.post("/adm/whatsapp/{firm_id}", adm::whatsapp::save);
    route.post("/adm/whatsapp/{firm_id}/check", adm::whatsapp::check);
    // One request to Meta and the check that follows take longer than the usual 30 seconds when Meta is slow.
    route
        .post("/adm/whatsapp/{firm_id}/register", adm::whatsapp::register)
        .middleware(Timeout::after(60.seconds()));
    route.delete("/adm/whatsapp/{firm_id}", adm::whatsapp::disconnect);
}

fn adm_admin_routes(route: &mut Router) {
    route.patch("/adm/site-identity/{firm_id}", adm::site_identity::save);
    route.post(
        "/adm/site-identity/{firm_id}/website-assistant",
        adm::site_identity::set_website_assistant,
    );
    route.put("/adm/site-identity/{firm_id}/website", adm::site_identity::save_website);
    route.post(
        "/adm/site-identity/{firm_id}/website-status",
        adm::site_identity::set_website_status,
    );
    route.post("/adm/site-identity/{firm_id}/erp-ai", adm::site_identity::set_erp_ai);
    route.post(
        "/adm/site-identity/{firm_id}/erp-ai-auto-run",
        adm::site_identity::set_erp_ai_auto_run,
    );
    route.post(
        "/adm/site-identity/{firm_id}/ai-limits",
        adm::site_identity::set_ai_limits,
    );
}

fn adm_admin_routes_2(route: &mut Router) {
    route.post(
        "/adm/site-identity/{firm_id}/microsoft-connector",
        adm::site_identity::set_microsoft_connector,
    );
    route.put("/adm/site-identity/{firm_id}/theme", adm::site_theme::update);
    route.post("/adm/site-identity/{firm_id}/theme/reset", adm::site_theme::reset);
    route.get("/adm/site-identity/{firm_id}/theme/logo", adm::site_theme::show_logo);
    route.get(
        "/adm/site-identity/{firm_id}/theme/favicon",
        adm::site_theme::show_favicon,
    );
    route
        .post("/adm/site-identity/{firm_id}/theme/logo", adm::site_theme::upload_logo)
        .middleware(limit_secure_upload(3))
        .middleware(crate::http::middleware::secure_upload_csrf);
}

fn adm_admin_routes_3(route: &mut Router) {
    route
        .post(
            "/adm/site-identity/{firm_id}/theme/favicon",
            adm::site_theme::upload_favicon,
        )
        .middleware(limit_secure_upload(1))
        .middleware(crate::http::middleware::secure_upload_csrf);
    route.get("/adm/users", adm::users::index);
    route.post("/adm/users/convites", adm::users::invite);
    route.post("/adm/users/{member_id}/convite/reenviar", adm::users::resend_invite);
    route.delete("/adm/users/{member_id}/convite", adm::users::cancel_invite);
    route.post("/adm/users/{member_id}/suspender", adm::users::suspend);
    route.post("/adm/users/{member_id}/reativar", adm::users::reactivate);
    route.post("/adm/users/sod-overrides", adm::users::relax_sod);
    route.delete("/adm/users/sod-overrides/{rule_key}", adm::users::restore_sod);
    route.get("/adm/users/revisao-acessos", adm::users::access_review);
    route.post("/adm/users/revisao-acessos", adm::users::confirm_access_review);
}

fn adm_admin_routes_4(route: &mut Router) {
    route.get("/adm/users/revisao-acessos.csv", adm::users::export_access_review_csv);
    route.patch("/adm/lead-distribution", adm::users::update_distribution);
    route.patch(
        "/adm/users/{member_id}/practice-areas",
        adm::users::update_practice_areas,
    );
    route.patch("/adm/users/{member_id}", adm::users::update);
    // Removing a member: soft delete with pseudonymization (#105)
    route
        .post("/adm/users/{member_id}/verificacao", adm::users::reset_two_factor)
        .middleware(Throttle::per_minute(10).bucket("reset-2fa"));
    route.get("/adm/users/{member_id}/trabalho", adm::users::open_work);
    route.post("/adm/users/{member_id}/trabalho", adm::users::hand_over_left_work);
    route.delete("/adm/users/{member_id}", adm::users::destroy);
    // Lawyers' OAB registrations (#27)
    route.post("/adm/users/{member_id}/oab", adm::oab_registrations::store);
    route.patch("/adm/oab/{id}", adm::oab_registrations::update);
    route.delete("/adm/oab/{id}", adm::oab_registrations::destroy);
}

fn lgpd_data_subject(route: &mut Router) {
    // LGPD data-subject requests (#76)
    route.get("/adm/lgpd", adm::lgpd_requests::index);
    route.post("/adm/lgpd", adm::lgpd_requests::store);
    route.get("/adm/lgpd/{id}", adm::lgpd_requests::show);
    route.post(
        "/adm/lgpd/{id}/verificar-identidade",
        adm::lgpd_requests::verify_identity,
    );
    route.post("/adm/lgpd/{id}/status", adm::lgpd_requests::update_status);
    route.post("/adm/lgpd/{id}/exportar", adm::lgpd_requests::enqueue_export);
    route.get("/adm/lgpd/{id}/exportar/download", adm::lgpd_requests::download_export);
    route.post("/adm/lgpd/{id}/decisao-eliminacao", adm::lgpd_requests::decide_deletion);
    route.post("/adm/lgpd/{id}/correcao", adm::lgpd_requests::record_correction);
    route.post(
        "/adm/lgpd/{id}/revogar-consentimento",
        adm::lgpd_requests::revoke_consent,
    );
}

fn adm_admin_routes_5(route: &mut Router) {
    route.post("/adm/lgpd/{id}/resposta", adm::lgpd_requests::send_response);
    route.post(
        "/adm/lgpd/{id}/resposta-provisoria",
        adm::lgpd_requests::send_interim_response,
    );
    // Confidentiality & LGPD controls (#74)
    route.get("/adm/acesso-emergencial", law::break_glass::index);
    route.post("/adm/acesso-emergencial/{id}/aprovar", law::break_glass::approve);
    route.post("/adm/acesso-emergencial/{id}/recusar", law::break_glass::reject);
    route.post("/adm/acesso-emergencial/{id}/revogar", law::break_glass::revoke);
    route.get("/adm/seguranca", adm::security::show_policy);
    route.patch("/adm/seguranca", adm::security::update_policy);
    route.get("/adm/seguranca/postura", adm::security::posture);
    route.get("/adm/incidentes", adm::incidents::index);
    route.post("/adm/incidentes", adm::incidents::store);
    route.get("/adm/incidentes/{id}", adm::incidents::show);
    route.patch("/adm/incidentes/{id}", adm::incidents::update);
    route.get("/adm/lgpd/governanca", adm::governance::show);
    route.patch("/adm/lgpd/governanca", adm::governance::update_record);
}

fn adm_admin_routes_6(route: &mut Router) {
    route
        .post("/adm/lgpd/governanca/ripd", adm::governance::upload_ripd)
        .middleware(limit_secure_upload(11))
        .middleware(secure_upload_csrf);
    // GED document disposal & retention policies (#65)
    route.get("/adm/eliminacao-documentos", adm::disposal::index);
    route.post("/adm/eliminacao-documentos/politicas", adm::disposal::update_policy);
    route.post("/adm/eliminacao-documentos/solicitar", adm::disposal::store_request);
    route.post("/adm/eliminacao-documentos/{id}/aprovar", adm::disposal::approve);
    route.post("/adm/eliminacao-documentos/{id}/rejeitar", adm::disposal::reject);
}

fn adm_public_api_routes(route: &mut Router) {
    // Public API: personal access tokens, signed outbound webhooks (#221, ADR 0078), and MCP opt-in (#397, ADR 0084)
    route.get("/adm/api", adm::public_api::index);
    route.post("/adm/api/mcp", adm::public_api::update_mcp);
    route.post("/adm/api/tokens", adm::public_api::store_token);
    route.post("/adm/api/tokens/{id}/rotate", adm::public_api::rotate_token);
    route.delete("/adm/api/tokens/{id}", adm::public_api::destroy_token);
    route.post("/adm/api/webhooks", adm::public_api::store_webhook);
    route.patch("/adm/api/webhooks/{id}", adm::public_api::update_webhook);
    route.delete("/adm/api/webhooks/{id}", adm::public_api::destroy_webhook);
    route.post(
        "/adm/api/webhooks/{id}/rotate-secret",
        adm::public_api::rotate_webhook_secret,
    );
    route.post(
        "/adm/api/webhooks/{id}/deliveries/{delivery_id}/redeliver",
        adm::public_api::redeliver_webhook,
    );
}
