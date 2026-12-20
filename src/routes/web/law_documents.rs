use laravel::auth::Authenticated;
use laravel::http::middleware::LimitUploads;
use laravel::prelude::*;

use crate::http::handlers::{erp, law};
use crate::models::User;

pub(super) fn routes(route: &mut Router) {
    publications(route);
    publication_watchlists(route);
    law_documents_routes(route);
    expiration_obligation_alerts(route);
    stagnation_alerts(route);
    statutory_stall_periods(route);
    publication_operations(route);
    law_documents_routes_2(route);
    law_documents_routes_3(route);
    law_documents_routes_4(route);
    law_documents_routes_5(route);
}

fn publications(route: &mut Router) {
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
}

fn publication_watchlists(route: &mut Router) {
    // Party-name & custom-term watchlists (#217)
    route.get(
        "/erp/juridico/publicacoes/monitoramento-nomes",
        law::publication_watchlists::index,
    );
    route.post(
        "/erp/juridico/publicacoes/monitoramento-nomes",
        law::publication_watchlists::store,
    );
    route.post(
        "/erp/juridico/publicacoes/monitoramento-nomes/{id}/alternar",
        law::publication_watchlists::toggle,
    );
    route.delete(
        "/erp/juridico/publicacoes/monitoramento-nomes/{id}",
        law::publication_watchlists::destroy,
    );
    route.post(
        "/erp/juridico/publicacoes/monitoramento-nomes/resultados/{hit_id}/vincular",
        law::publication_watchlists::link_hit,
    );
    route.post(
        "/erp/juridico/publicacoes/monitoramento-nomes/resultados/{hit_id}/descartar",
        law::publication_watchlists::dismiss_hit,
    );
}

fn law_documents_routes(route: &mut Router) {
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
}

fn expiration_obligation_alerts(route: &mut Router) {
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
}

fn stagnation_alerts(route: &mut Router) {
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
}

fn statutory_stall_periods(route: &mut Router) {
    // Statutory stall periods of a case (#106)
    route.put(
        "/erp/juridico/cases/{id}/prazos-legais-paralisacao",
        law::case_stall_periods::update,
    );
}

fn publication_operations(route: &mut Router) {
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
}

fn law_documents_routes_2(route: &mut Router) {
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
}

fn law_documents_routes_3(route: &mut Router) {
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
}

fn law_documents_routes_4(route: &mut Router) {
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
}

fn law_documents_routes_5(route: &mut Router) {
    route.post(
        "/erp/juridico/agentes/{session_id}/propostas/{proposal_id}/rejeitar",
        law::agents::reject_proposal,
    );
}
