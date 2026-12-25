mod adm_admin;
mod crm;
mod law_agents;
mod law_cases;
mod law_documents;
mod law_secrecy;

use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::http::middleware::Throttle;
use laravel::prelude::*;

use crate::http::handlers::{adm, auth, erp, invites, marketing, password_recovery, portal, site};
use crate::http::middleware::resolve_firm::{require_marketing_host, require_public_intake, require_public_website};
use crate::http::middleware::{
    limit_secure_upload, portal_security_headers, private_no_store, require_portal_session, secure_upload_csrf,
};

pub fn routes(route: &mut Router) {
    marketing_routes(route);
    site_routes(route);
    portal_routes(route);
    account_routes(route);
    assistant_routes(route);
    route.fallback(async || laravel::abort(404));
}

fn marketing_routes(route: &mut Router) {
    // ActaZ marketing host routes (#210); return 404 on tenant/default hosts.
    route
        .get("/seguranca", marketing::seguranca)
        .middleware(require_marketing_host);
    route
        .get("/llms.txt", marketing::llms)
        .middleware(require_marketing_host);
    route
        .get("/planos", marketing::planos)
        .middleware(require_marketing_host);
    route
        .get("/produtos", marketing::produtos)
        .middleware(require_marketing_host);
    route
        .get("/solucoes", marketing::solucoes)
        .middleware(require_marketing_host);
    route
        .get("/recursos", marketing::recursos)
        .middleware(require_marketing_host);
    route.get("/blog", marketing::blog).middleware(require_marketing_host);
    route
        .get("/blog/{slug}", marketing::blog_post)
        .middleware(require_marketing_host);
    route
        .get("/empresa", marketing::empresa)
        .middleware(require_marketing_host);
    route
        .post("/contato-comercial", marketing::store_contact)
        .middleware(require_marketing_host)
        .middleware(Throttle::per_minute(5).bucket("marketing-contact"));
}

/// Public institutional website. A page or form that shows content belongs in the group: the switch "Site público"
/// closes it (ADR 0091).
fn site_routes(route: &mut Router) {
    route.get("/", site::home);
    route.get("/privacidade", site::privacy);
    route.middleware(require_public_website).group(|route| {
        route.get("/escritorio", site::office);
        route.get("/atuacao", site::practice_areas);
        route.get("/atuacao/{slug}", site::practice_area);
        route.get("/agendamento", site::booking);
        route.get("/clientes", site::clients);
        route.get("/contato", site::contact);
        route
            .post("/contato", site::store_contact)
            .middleware(require_public_intake)
            .middleware(Throttle::per_minute(5));
        route
            .post("/agendamento", site::store_booking)
            .middleware(require_public_intake)
            .middleware(Throttle::per_minute(5));
        route
            .post("/chatbot/messages", site::store_chatbot_message)
            .middleware(require_public_intake)
            .middleware(Throttle::per_minute(20));
        route
            .post("/chatbot/leads", site::store_chatbot_lead)
            .middleware(require_public_intake)
            .middleware(Throttle::per_minute(5));
    });
}

/// What the firm released to the client (#519).
fn portal_releases(route: &mut Router) {
    route.get("/arquivos/{id}/download", portal::download_released_file);
    route.get("/faturas", portal::list_invoices);
    route.get("/faturas/{id}", portal::show_invoice);
    route.get("/faturas/{id}/pdf", portal::download_invoice);
}

fn portal_routes(route: &mut Router) {
    // Client portal (#62, ADR 0058): isolated auth realm, noindex, no-store, encrypted history.
    route
        .prefix("/portal")
        .middleware(portal_security_headers)
        .group(|route| {
            route.get("/entrar", portal::show_login);
            route
                .post("/entrar", portal::request_login)
                .middleware(Throttle::per_minute(5).bucket("portal-login"));
            route.get("/codigo", portal::show_code);
            route
                .post("/codigo", portal::verify_code)
                .middleware(Throttle::per_minute(10).bucket("portal-otp"));
            route.get("/magic", portal::show_magic_confirm);
            route
                .post("/magic", portal::verify_magic)
                .middleware(Throttle::per_minute(10).bucket("portal-magic"));
            route.get("/privacidade", portal::privacy);

            route.middleware(require_portal_session).group(|route| {
                route.get("/", portal::index);
                route.get("/meus-dados", portal::my_data);
                route.post("/meus-dados", portal::store_my_data_request);
                route.get("/meus-dados/{id}/download", portal::download_my_data_export);
                route.get("/processos/{id}", portal::show_case);
                route.get("/documentos/{id}/download", portal::download_own_file);
                portal_releases(route);
                route
                    .post("/solicitacoes/{id}/upload", portal::upload_document)
                    .middleware(limit_secure_upload(11))
                    .middleware(secure_upload_csrf)
                    .middleware(Throttle::per_minute(10).bucket("portal-upload"));
                route.post("/sair", portal::logout);
                route.post("/sair-de-todos", portal::logout_everywhere);
            });
        });
}

fn account_routes(route: &mut Router) {
    route
        .get("/convites/{token}", invites::show)
        .middleware(Throttle::per_minute(10).bucket("invite-accept"));
    route
        .post("/convites/{token}", invites::store)
        .middleware(Throttle::per_minute(10).bucket("invite-accept"));

    route.middleware(RedirectIfAuthenticated).group(|route| {
        route.get("/login", auth::show_login);
        route.post("/login", auth::login);
        route.get("/login/2fa", auth::show_two_factor_challenge);
        route
            .post("/login/2fa", auth::verify_two_factor_challenge)
            .middleware(Throttle::per_minute(10).bucket("login-2fa"));
    });
    password_recovery_routes(route);

    route.middleware(Authenticate).group(|route| {
        route.post("/logout", auth::logout);
        route.get("/seguranca/2fa", adm::security::show_two_factor);
        route.post("/seguranca/2fa/iniciar", adm::security::start_two_factor);
        route.post("/seguranca/2fa/confirmar", adm::security::confirm_two_factor);
        route.delete("/seguranca/2fa", adm::security::disable_two_factor);
        route.post("/seguranca/senha", adm::security::change_password);
        route.post("/seguranca/sair-de-todos", auth::logout_everywhere);
        notification_routes(route);

        route.get("/erp", erp::dashboard);
        route.post("/erp/primeiros-passos/ocultar", erp::hide_first_steps);

        crm::routes(route);
        law_cases::routes(route);
        law_documents::routes(route);
        law_secrecy::routes(route);
        adm_admin::routes(route);
    });
}

fn notification_routes(route: &mut Router) {
    route.get("/erp/notificacoes", erp::notifications::index);
    route.post("/erp/notificacoes/{id}/ler", erp::notifications::mark_read);
    route.post("/erp/notificacoes/ler-todas", erp::notifications::mark_all_read);
    route.put("/erp/notificacoes/preferencias", erp::notifications::update_preferences);
}

fn password_recovery_routes(route: &mut Router) {
    route.middleware(RedirectIfAuthenticated).group(|route| {
        route.get("/esqueci-senha", password_recovery::show_request);
        route
            .post("/esqueci-senha", password_recovery::send_link)
            .middleware(Throttle::per_minute(5).bucket("password-recovery"));
    });
    // Not in the group above: the link must also open in a browser where somebody is signed in.
    route.get("/redefinir-senha", password_recovery::show_reset);
    route
        .post("/redefinir-senha", password_recovery::reset)
        .middleware(Throttle::per_minute(10).bucket("password-reset"));
}

/// The header comes before the login check, so a 401 carries it as well (ADR 0083).
fn assistant_routes(route: &mut Router) {
    route
        .middleware((private_no_store, Authenticate))
        .group(law_agents::routes);
}
