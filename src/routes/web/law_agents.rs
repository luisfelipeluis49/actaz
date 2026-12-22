//! The assistant (#52, #53, #393). The whole group is wrapped in `private_no_store` (ADR 0083).

use laravel::http::middleware::LimitUploads;
use laravel::prelude::*;

use crate::http::handlers::law;
use crate::http::middleware::secure_upload_csrf;

pub(super) fn routes(route: &mut Router) {
    sessions_and_runs(route);
    run_actions(route);
    proposal_decisions(route);
    audit(route);
}

fn sessions_and_runs(route: &mut Router) {
    route.get("/erp/juridico/agentes", law::agents::index);
    route.get("/erp/juridico/agentes/painel", law::agents::panel);
    route.get("/erp/juridico/agentes/runs/{run_id}", law::agents::show_run);
    route
        .post("/erp/juridico/agentes", law::agents::store)
        .middleware(LimitUploads::megabytes(18))
        .middleware(secure_upload_csrf);
    route.get("/erp/juridico/agentes/{id}", law::agents::show);
    route
        .post("/erp/juridico/agentes/{id}/runs", law::agents::store_run)
        .middleware(LimitUploads::megabytes(18))
        .middleware(secure_upload_csrf);
}

fn run_actions(route: &mut Router) {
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
        "/erp/juridico/agentes/{session_id}/runs/{run_id}/parar",
        law::agents::stop_run,
    );
}

fn proposal_decisions(route: &mut Router) {
    route.post(
        "/erp/juridico/agentes/{session_id}/propostas/{proposal_id}/aprovar",
        law::agents::approve_proposal,
    );
    route.post(
        "/erp/juridico/agentes/{session_id}/propostas/{proposal_id}/rejeitar",
        law::agents::reject_proposal,
    );
}

fn audit(route: &mut Router) {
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
