use laravel::auth::{Authenticate, Authenticated, RedirectIfAuthenticated};
use laravel::http::middleware::{LimitUploads, Throttle};
use laravel::prelude::*;

use crate::http::handlers::{
    adm, agenda, auth, deadline_completions, deadline_previews, deadlines, erp, invites, law, portal, site,
};
use crate::http::middleware::resolve_firm::require_public_intake;
use crate::http::middleware::{portal_security_headers, require_portal_session, secure_upload_csrf};
use crate::models::User;

pub fn routes(route: &mut Router) {
    // Public institutional website
    route.get("/", site::home);
    route.get("/escritorio", site::office);
    route.get("/atuacao", site::practice_areas);
    route.get("/atuacao/{slug}", site::practice_area);
    route.get("/agendamento", site::booking);
    route.get("/clientes", site::clients);
    route.get("/contato", site::contact);
    route.get("/privacidade", site::privacy);
    route.get("/site-assets/logo", site::logo);
    route.get("/site-assets/favicon", site::favicon);
    route.get("/sitemap.xml", site::sitemap);
    route.get("/robots.txt", site::robots);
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
            route
                .get("/magic", portal::verify_magic)
                .middleware(Throttle::per_minute(10).bucket("portal-magic"));
            route.get("/privacidade", portal::privacy);

            route.middleware(require_portal_session).group(|route| {
                route.get("/", portal::index);
                route.get("/meus-dados", portal::my_data);
                route.post("/meus-dados", portal::store_my_data_request);
                route.get("/meus-dados/{id}/download", portal::download_my_data_export);
                route.get("/processos/{id}", portal::show_case);
                route
                    .post("/solicitacoes/{id}/upload", portal::upload_document)
                    .middleware(LimitUploads::megabytes(11))
                    .middleware(secure_upload_csrf)
                    .middleware(Throttle::per_minute(10).bucket("portal-upload"));
                route.post("/sair", portal::logout);
                route.post("/sair-de-todos", portal::logout_everywhere);
            });
        });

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

    route.middleware(Authenticate).group(|route| {
        route.post("/logout", auth::logout);
        route.get("/seguranca/2fa", adm::security::show_two_factor);
        route.post("/seguranca/2fa/iniciar", adm::security::start_two_factor);
        route.post("/seguranca/2fa/confirmar", adm::security::confirm_two_factor);
        route.delete("/seguranca/2fa", adm::security::disable_two_factor);
        route.post("/seguranca/senha", adm::security::change_password);
        route.post("/erp/notificacoes/{id}/ler", law::break_glass::mark_notification_read);

        route.get("/erp", erp::dashboard);

        // Shared Agenda & Tasks board (CRM, Jurídico and ADM)
        agenda::routes(route);

        // CRM modules
        erp::funnel::routes(route);
        erp::intake_checklists::routes(route);
        erp::proposals::routes(route);
        erp::timesheets::routes(route);
        erp::contacts::routes(route);
        erp::portal::routes(route);
        erp::whatsapp::routes(route);
        erp::follow_ups::routes(route);
        erp::crm_reports::routes(route);
        erp::finance::routes(route);
        erp::finance_books::routes(route);
        erp::client_funds::routes(route);
        erp::invoicing::routes(route);
        erp::expenses::routes(route);
        erp::payment_charges::routes(route);
        erp::capture::routes(route);
        route.get("/erp/crm/contratos", || async { Redirect::to("/erp/crm/contacts") });
        // Law (Jurídico) modules
        // Case registry and dossier (#23)
        route.get("/erp/juridico/processos", law::cases::index);
        route.get("/erp/juridico/processos/novo", law::cases::create);
        route.post("/erp/juridico/processos", law::cases::store);
        route.get("/erp/juridico/cases/{id}", law::cases::show);
        law::case_fees::routes(route);
        route.get("/erp/juridico/cases/{id}/editar", law::cases::edit);
        route.put("/erp/juridico/cases/{id}", law::cases::update);
        route.patch(
            "/erp/juridico/cases/{id}/confidencialidade",
            law::cases::update_confidentiality,
        );
        route.post("/erp/juridico/cases/{id}/acesso-emergencial", law::break_glass::store);
        // Deadlines (#24)
        route.get("/erp/juridico/prazos", deadlines::index);
        route.get("/erp/juridico/prazos/novo", deadlines::create);
        route.post("/erp/juridico/prazos", deadlines::store);
        route.get("/erp/juridico/prazos/calculo", deadline_previews::show);
        // Deadline work workflow (#29): /conclusao is now the double-check that completes a filed deadline.
        route.get("/erp/juridico/prazos/{id}", law::deadline_details::show);
        route.post("/erp/juridico/prazos/{id}/atribuicao", law::deadline_assignments::store);
        route.post("/erp/juridico/prazos/{id}/inicio", law::deadline_starts::store);
        route
            .post("/erp/juridico/prazos/{id}/protocolo", law::deadline_filings::store)
            .middleware(LimitUploads::megabytes(6))
            .middleware(crate::http::middleware::secure_upload_csrf);
        route.post("/erp/juridico/prazos/{id}/conclusao", deadline_completions::store);
        route.post("/erp/juridico/prazos/{id}/devolucao", law::deadline_returns::store);
        route.get(
            "/erp/juridico/prazos/{id}/comprovantes/{proof_id}",
            law::filing_proofs::show,
        );
        // Court calendar and deadline recalculation reviews (#25)
        route.get("/erp/juridico/calendario", law::calendar_entries::index);
        route.get("/erp/juridico/calendario/novo", law::calendar_entries::create);
        route.post("/erp/juridico/calendario", law::calendar_entries::store);
        route.get("/erp/juridico/calendario/sugestoes", law::calendar_suggestions::index);
        route.get(
            "/erp/juridico/calendario/sugestoes/{id}/aprovacao",
            law::calendar_suggestion_approvals::create,
        );
        route.post(
            "/erp/juridico/calendario/sugestoes/{id}/aprovacao",
            law::calendar_suggestion_approvals::store,
        );
        route.post(
            "/erp/juridico/calendario/sugestoes/{id}/rejeicao",
            law::calendar_suggestion_rejections::store,
        );
        route.get("/erp/juridico/calendario/{id}/editar", law::calendar_entries::edit);
        route.put("/erp/juridico/calendario/{id}", law::calendar_entries::update);
        route.post(
            "/erp/juridico/calendario/{id}/revogacao",
            law::calendar_entry_revocations::store,
        );
        route.post(
            "/erp/juridico/prazos/revisoes/{id}/aceite",
            law::deadline_review_acceptances::store,
        );
        route.post(
            "/erp/juridico/prazos/revisoes/{id}/descarte",
            law::deadline_review_dismissals::store,
        );
        // Hearings and expert examinations (#30)
        route.get("/erp/juridico/audiencias-pericias", law::court_events::index);
        route.post("/erp/juridico/audiencias", law::hearings::store);
        route.put("/erp/juridico/audiencias/{id}", law::hearings::update);
        route.delete("/erp/juridico/audiencias/{id}", law::hearings::destroy);
        // Deadlines counted back from a hearing (#103, F4)
        route.post("/erp/juridico/audiencias/{id}/prazos", law::hearing_deadlines::store);
        route.post("/erp/juridico/pericias", law::expert_examinations::store);
        route.put("/erp/juridico/pericias/{id}", law::expert_examinations::update);
        route.delete("/erp/juridico/pericias/{id}", law::expert_examinations::destroy);
        route.post(
            "/erp/juridico/pericias/{id}/prazos",
            law::expert_examination_deadlines::store,
        );
        // Publications (#27)
        route.get("/erp/juridico/publicacoes", law::publications::index);
        route.get("/erp/juridico/publicacoes/{id}", law::publications::show);
        route.post(
            "/erp/juridico/publicacoes/{id}/processo",
            law::publications::links::store,
        );
        route.post(
            "/erp/juridico/publicacoes/{id}/descarte",
            law::publications::dismissals::store,
        );
        route.delete(
            "/erp/juridico/publicacoes/{id}/descarte",
            law::publications::dismissals::destroy,
        );
        route.post(
            "/erp/juridico/publicacoes/{id}/prazos",
            law::publications::deadlines::store,
        );
        // Electronic signatures (#67, ADR 0068)
        route.get("/erp/juridico/assinaturas", law::signatures::index);
        route.post("/erp/juridico/assinaturas", law::signatures::store);
        route.post("/erp/juridico/assinaturas/{id}/envio", law::signatures::send);
        route.post("/erp/juridico/assinaturas/{id}/consultar", law::signatures::consult);
        route.post("/erp/juridico/assinaturas/{id}/cancelamento", law::signatures::cancel);
        // Expiration and obligation alerts (#68, ADR 0067)
        route.get("/erp/juridico/vencimentos", law::document_obligations::index);
        route.post("/erp/juridico/vencimentos", law::document_obligations::store);
        route.get(
            "/erp/juridico/vencimentos/exportar.csv",
            law::document_obligations::export,
        );
        route.post("/erp/juridico/vencimentos/{id}/acao", law::document_obligations::close);
        route.post(
            "/erp/juridico/vencimentos/{id}/adiamento",
            law::document_obligations::snooze,
        );
        route.post(
            "/erp/juridico/vencimentos/{id}/responsavel",
            law::document_obligations::reassign,
        );
        // Stagnation alerts (#31)
        route.get("/erp/juridico/processos-parados", law::stagnation_alerts::index);
        route.post(
            "/erp/juridico/processos-parados/{id}/descarte",
            law::stagnation_alert_dismissals::store,
        );
        route.get("/erp/juridico/processos-parados/regras", law::stagnation_rules::index);
        route.post("/erp/juridico/processos-parados/regras", law::stagnation_rules::store);
        route.put(
            "/erp/juridico/processos-parados/regras/{id}",
            law::stagnation_rules::update,
        );
        route.delete(
            "/erp/juridico/processos-parados/regras/{id}",
            law::stagnation_rules::destroy,
        );
        // Statutory stall periods of a case (#106)
        route.put(
            "/erp/juridico/cases/{id}/prazos-legais-paralisacao",
            law::case_stall_periods::update,
        );
        // Publication operations (#89, #90, #91)
        route.get(
            "/erp/juridico/prazos/revisoes-publicacao/{id}",
            law::publication_reviews::show,
        );
        route.get(
            "/erp/juridico/prazos/revisoes-publicacao/{id}/calculo",
            law::publication_reviews::previews::show,
        );
        route.post(
            "/erp/juridico/prazos/revisoes-publicacao/{id}/decisao",
            law::publication_reviews::decisions::store,
        );
        route.get("/erp/juridico/reconciliacao-cadernos", law::caderno_runs::index);
        law::vault::routes(route);
        law::document_templates::routes(route);
        law::external_files::routes(route);
        law::document_requirements::routes(route);
        law::memory::routes(route);
        route.get("/erp/juridico/faturamento", |u: Authenticated<User>| async move {
            erp::module_placeholder(
                u,
                "law",
                "faturamento",
                "Finanças & Faturamento",
                "Honorários, timesheets, despesas, faturas, boleto e PIX.",
            )
            .await
        });
        route.get("/erp/juridico/agentes", law::agents::index);
        route
            .post("/erp/juridico/agentes", law::agents::store)
            .middleware(LimitUploads::megabytes(18))
            .middleware(crate::http::middleware::secure_upload_csrf);
        route.get("/erp/juridico/agentes/{id}", law::agents::show);
        route
            .post("/erp/juridico/agentes/{id}/runs", law::agents::store_run)
            .middleware(LimitUploads::megabytes(18))
            .middleware(crate::http::middleware::secure_upload_csrf);
        route.get("/erp/juridico/agentes/{id}/auditoria", law::agent_audits::show);
        route.get(
            "/erp/juridico/agentes/{id}/runs/{run_id}/auditoria.json",
            law::agent_audits::export_json,
        );
        route.get(
            "/erp/juridico/agentes/{id}/runs/{run_id}/auditoria.csv",
            law::agent_audits::export_csv,
        );
        route.put(
            "/erp/juridico/agentes/{session_id}/runs/{run_id}/plan",
            law::agents::update_plan,
        );
        route.post(
            "/erp/juridico/agentes/{session_id}/runs/{run_id}/plan/aprovar",
            law::agents::approve_plan,
        );
        route.post(
            "/erp/juridico/agentes/{session_id}/runs/{run_id}/plan/cancelar",
            law::agents::cancel_plan,
        );
        route.post(
            "/erp/juridico/agentes/{session_id}/propostas/{proposal_id}/aprovar",
            law::agents::approve_proposal,
        );
        route.post(
            "/erp/juridico/agentes/{session_id}/propostas/{proposal_id}/rejeitar",
            law::agents::reject_proposal,
        );
        // Sealed cases and court credentials vault (#28)
        route.post("/erp/juridico/cases/{id}/membros", law::case_members::store);
        route.delete("/erp/juridico/cases/{id}/membros/{user_id}", law::case_members::destroy);
        route.put("/erp/juridico/cases/{id}/sigilo-estrito", law::strict_seals::update);
        // Lifting the secrecy, releasing the case, and LGPD erasure requests (#105)
        route.post(
            "/erp/juridico/cases/{id}/levantamento-sigilo",
            law::secrecy_liftings::store,
        );
        route.post("/erp/juridico/cases/{id}/liberacao", law::case_releases::store);
        route.post(
            "/erp/juridico/cases/{id}/pedidos-eliminacao",
            law::erasure_requests::store,
        );
        route.get("/erp/juridico/cofre", law::court_credentials::index);
        route.post("/erp/juridico/cofre", law::court_credentials::store);
        route.put("/erp/juridico/cofre/{id}", law::court_credentials::update);
        route.delete("/erp/juridico/cofre/{id}", law::court_credentials::destroy);
        route
            .post(
                "/erp/juridico/cofre/{id}/revelacao",
                law::court_credential_reveals::store,
            )
            .middleware(Throttle::per_minute(10));
        // Domicílio Judicial Eletrônico for client companies (#82)
        route.get("/erp/juridico/domicilio", law::domicilio::clients::index);
        route.post("/erp/juridico/domicilio", law::domicilio::clients::store);
        route.get("/erp/juridico/domicilio/{id}", law::domicilio::clients::show);
        route.put("/erp/juridico/domicilio/{id}", law::domicilio::clients::update);
        route.put(
            "/erp/juridico/domicilio/{id}/checklist",
            law::domicilio::checklists::update,
        );
        route.post(
            "/erp/juridico/domicilio/{id}/representantes",
            law::domicilio::representatives::store,
        );
        route.delete(
            "/erp/juridico/domicilio/{id}/representantes/{representative_id}",
            law::domicilio::representatives::destroy,
        );
        route.put(
            "/erp/juridico/domicilio/{id}/credenciais",
            law::domicilio::credentials::store,
        );
        route.delete(
            "/erp/juridico/domicilio/{id}/credenciais",
            law::domicilio::credentials::destroy,
        );
        route
            .post(
                "/erp/juridico/domicilio/{id}/teste-conexao",
                law::domicilio::connection_tests::store,
            )
            .middleware(Throttle::per_minute(6));
        route.put(
            "/erp/juridico/domicilio/{id}/monitoramento",
            law::domicilio::monitoring::update,
        );
        route.get(
            "/erp/juridico/domicilio/comunicacoes/{id}",
            law::domicilio::communications::show,
        );
        route.put(
            "/erp/juridico/domicilio/comunicacoes/{id}",
            law::domicilio::communications::update,
        );
        route
            .post(
                "/erp/juridico/domicilio/comunicacoes/{id}/abertura",
                law::domicilio::openings::store,
            )
            .middleware(Throttle::per_minute(10));
        route.post(
            "/erp/juridico/domicilio/comunicacoes/{id}/tarefa",
            law::domicilio::justification_tasks::store,
        );
        // Legal calculators (#69, ADR 0070): pure computation, nothing stored
        route.get("/erp/juridico/calculadoras", law::calculators::index);
        route.post("/erp/juridico/calculadoras/correcao", law::calculators::correction);
        route.post(
            "/erp/juridico/calculadoras/verbas-rescisorias",
            law::calculators::severance,
        );
        route.post("/erp/juridico/calculadoras/honorarios", law::calculators::fee);
        route.post("/erp/juridico/calculadoras/parcelas", law::calculators::installments);
        route.get("/erp/juridico/monitoramento", |u: Authenticated<User>| async move {
            erp::module_placeholder(
                u,
                "law",
                "monitoramento",
                "Extração & Monitoramento Público",
                "Monitoramento automatizado de dados públicos e tribunais.",
            )
            .await
        });
        route.get("/erp/juridico/jurimetria", |u: Authenticated<User>| async move {
            erp::module_placeholder(
                u,
                "law",
                "jurimetria",
                "Analytics & Jurimetria",
                "Previsões de êxito por cliente, matéria, parte, juiz e comarca.",
            )
            .await
        });
        route.get("/erp/juridico/tributos", |u: Authenticated<User>| async move {
            erp::module_placeholder(
                u,
                "law",
                "tributos",
                "Tributos",
                "Apuração e acompanhamento tributário do escritório.",
            )
            .await
        });

        // ADM (Administrativo) modules
        route.get("/erp/adm/financas", |u: Authenticated<User>| async move {
            erp::module_placeholder(
                u,
                "adm",
                "financas",
                "Finanças",
                "Contas a pagar/receber, fluxo de caixa, conciliação e escrituração.",
            )
            .await
        });
        route.get("/adm/site-identity", adm::site_identity::show);
        route.get("/adm/whatsapp", adm::whatsapp::show);
        route.post("/adm/whatsapp/{firm_id}", adm::whatsapp::save);
        route.delete("/adm/whatsapp/{firm_id}", adm::whatsapp::disconnect);
        route.patch("/adm/site-identity/{firm_id}", adm::site_identity::save);
        route.post(
            "/adm/site-identity/{firm_id}/website-assistant",
            adm::site_identity::set_website_assistant,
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
            .middleware(LimitUploads::megabytes(3))
            .middleware(crate::http::middleware::secure_upload_csrf);
        route
            .post(
                "/adm/site-identity/{firm_id}/theme/favicon",
                adm::site_theme::upload_favicon,
            )
            .middleware(LimitUploads::megabytes(1))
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
        route.get("/adm/users/revisao-acessos.csv", adm::users::export_access_review_csv);
        route.patch("/adm/lead-distribution", adm::users::update_distribution);
        route.patch(
            "/adm/users/{member_id}/practice-areas",
            adm::users::update_practice_areas,
        );
        route.patch("/adm/users/{member_id}", adm::users::update);
        // Removing a member: soft delete with pseudonymization (#105)
        route.delete("/adm/users/{member_id}", adm::users::destroy);
        // Lawyers' OAB registrations (#27)
        route.post("/adm/users/{member_id}/oab", adm::oab_registrations::store);
        route.patch("/adm/oab/{id}", adm::oab_registrations::update);
        route.delete("/adm/oab/{id}", adm::oab_registrations::destroy);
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
        route.post("/adm/lgpd/{id}/resposta", adm::lgpd_requests::send_response);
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
        route
            .post("/adm/lgpd/governanca/ripd", adm::governance::upload_ripd)
            .middleware(LimitUploads::megabytes(11))
            .middleware(secure_upload_csrf);
        // GED document disposal & retention policies (#65)
        route.get("/adm/eliminacao-documentos", adm::disposal::index);
        route.post("/adm/eliminacao-documentos/politicas", adm::disposal::update_policy);
        route.post("/adm/eliminacao-documentos/solicitar", adm::disposal::store_request);
        route.post("/adm/eliminacao-documentos/{id}/aprovar", adm::disposal::approve);
        route.post("/adm/eliminacao-documentos/{id}/rejeitar", adm::disposal::reject);
        route.get("/erp/adm/relatorios", |u: Authenticated<User>| async move {
            erp::module_placeholder(
                u,
                "adm",
                "relatorios",
                "Relatórios",
                "Conversão, perdas, KPIs, financeiro, taxa de êxito e tarefas.",
            )
            .await
        });
    });

    route.fallback(async || laravel::abort(404));
}
