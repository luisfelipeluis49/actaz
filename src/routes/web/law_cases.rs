use laravel::http::middleware::Throttle;
use laravel::prelude::*;

use crate::http::handlers::{deadline_completions, deadline_previews, deadlines, law};
use crate::http::middleware::limit_secure_upload;

pub(super) fn routes(route: &mut Router) {
    case_registry(route);
    deadline_routes(route);
    deadline_work_workflow(route);
    assisted_filing_routes(route);
    automated_filing_routes(route);
    certificate_vault_routes(route);
    court_calendar_deadline(route);
    law_cases_routes(route);
    hearings_expert_examinations(route);
    legal_authority_routes(route);
}

fn case_registry(route: &mut Router) {
    // Law (Jurídico) modules
    // Case registry and dossier (#23)
    route.get("/erp/juridico/processos", law::cases::index);
    route.get("/erp/juridico/processos/novo", law::cases::create);
    route.post("/erp/juridico/processos", law::cases::store);
    route.post("/erp/juridico/processos/mesmo-numero", law::cases::same_number);
    route.get(
        "/erp/juridico/processos/sem-encerramento",
        law::cases::missing_closing_dates,
    );
    route.put("/erp/juridico/cases/{id}/encerramento", law::cases::set_closing_date);
    route.get("/erp/juridico/cases/{id}", law::cases::show);
    law::case_conflicts::routes(route);
    law::case_fees::routes(route);
    route.get("/erp/juridico/cases/{id}/editar", law::cases::edit);
    route.put("/erp/juridico/cases/{id}", law::cases::update);
    route.put("/erp/juridico/cases/{id}/calendario", law::cases::update_calendar_place);
    route.patch(
        "/erp/juridico/cases/{id}/confidencialidade",
        law::cases::update_confidentiality,
    );
    route.post("/erp/juridico/cases/{id}/acesso-emergencial", law::break_glass::store);
    // Plain-language client explanations of case acts (#220, ADR 0082)
    route.post(
        "/erp/juridico/cases/{case_id}/explicacoes",
        law::case_act_explanations::store,
    );
    route.post(
        "/erp/juridico/cases/{case_id}/explicacoes/{id}/aprovar",
        law::case_act_explanations::approve,
    );
    route.post(
        "/erp/juridico/cases/{case_id}/explicacoes/{id}/rejeitar",
        law::case_act_explanations::reject,
    );
}

fn deadline_routes(route: &mut Router) {
    // Deadlines (#24)
    route.get("/erp/juridico/prazos", deadlines::index);
    route.get("/erp/juridico/prazos/novo", deadlines::create);
    route.post("/erp/juridico/prazos", deadlines::store);
    route.get("/erp/juridico/prazos/calculo", deadline_previews::show);
    route.get("/erp/juridico/prazos/responsaveis", law::deadline_people::index);
    deadline_changes(route);
}

fn deadline_changes(route: &mut Router) {
    // Correct, set the date by hand, cancel (#519, ADR 0097)
    route.get("/erp/juridico/prazos/{id}/correcao", law::deadline_corrections::edit);
    route.put("/erp/juridico/prazos/{id}/correcao", law::deadline_corrections::update);
    route.get("/erp/juridico/prazos/{id}/data", law::deadline_dates::show);
    route.put("/erp/juridico/prazos/{id}/data", law::deadline_dates::update);
    route.post(
        "/erp/juridico/prazos/{id}/cancelamento",
        law::deadline_cancellations::store,
    );
    // A person says a deadline whose publication was moved belongs to its case (#519).
    route.post(
        "/erp/juridico/prazos/{id}/publicacao-movida/conferencia",
        law::deadline_move_checks::store,
    );
}

fn deadline_work_workflow(route: &mut Router) {
    // Deadline work workflow (#29): /conclusao is now the double-check that completes a filed deadline.
    route.get("/erp/juridico/prazos/{id}", law::deadline_details::show);
    route.post("/erp/juridico/prazos/{id}/atribuicao", law::deadline_assignments::store);
    route.post("/erp/juridico/prazos/{id}/inicio", law::deadline_starts::store);
    route
        .post("/erp/juridico/prazos/{id}/protocolo", law::deadline_filings::store)
        .middleware(limit_secure_upload(6))
        .middleware(crate::http::middleware::secure_upload_csrf);
    route.post("/erp/juridico/prazos/{id}/conclusao", deadline_completions::store);
    route.post("/erp/juridico/prazos/{id}/devolucao", law::deadline_returns::store);
    route.get(
        "/erp/juridico/prazos/{id}/comprovantes/{proof_id}",
        law::filing_proofs::show,
    );
}

fn assisted_filing_routes(route: &mut Router) {
    // Assisted court filing (#212, ADR 0079)
    route.get("/erp/juridico/peticionamento", law::filing_packages::index);
    route.get("/erp/juridico/peticionamento/{id}", law::filing_packages::show);
    route.post(
        "/erp/juridico/cases/{case_id}/peticionamento",
        law::filing_packages::store,
    );
    route.post("/erp/juridico/peticionamento/{id}/anexos", law::filing_packages::attach);
    route.delete(
        "/erp/juridico/peticionamento/{id}/anexos/{attachment_id}",
        law::filing_packages::detach,
    );
    route.post(
        "/erp/juridico/peticionamento/{id}/pre-check",
        law::filing_packages::preflight,
    );
    route.post(
        "/erp/juridico/peticionamento/{id}/confirmar",
        law::filing_packages::confirm,
    );
    route.post(
        "/erp/juridico/peticionamento/{id}/conferencia",
        law::filing_packages::double_check,
    );
    route
        .post(
            "/erp/juridico/peticionamento/{id}/protocolar",
            law::filing_packages::submit,
        )
        .middleware(limit_secure_upload(6))
        .middleware(crate::http::middleware::secure_upload_csrf);
    route.post(
        "/erp/juridico/peticionamento/{id}/cancelar",
        law::filing_packages::cancel,
    );
}

fn automated_filing_routes(route: &mut Router) {
    // PJe automated filing (#359, ADR 0079)
    route.post(
        "/erp/juridico/peticionamento/{id}/protocolar-bot",
        law::filing_packages::submit_bot,
    );
    route.post(
        "/erp/juridico/peticionamento/{id}/confirmar-conferencia-tribunal",
        law::filing_packages::confirm_court_check,
    );
}

fn certificate_vault_routes(route: &mut Router) {
    // Certificate Custody Vault (#359, ADR 0079). Reading a certificate is slow on purpose, so it is throttled.
    route.get("/erp/juridico/certificados", law::filing_credentials::index);
    route.post(
        "/erp/juridico/certificados/a1-opt-in",
        law::filing_credentials::update_a1_opt_in,
    );
    route.post("/erp/juridico/certificados/cpf", law::filing_member_cpfs::store);
    route.post(
        "/erp/juridico/certificados/cloud-a3",
        law::filing_credentials::enroll_cloud_a3,
    );
    route
        .post(
            "/erp/juridico/certificados/a1/inspecionar",
            law::filing_credentials::inspect_a1,
        )
        .middleware(Throttle::per_minute(20).bucket("certificate-inspect"))
        .middleware(limit_secure_upload(1))
        .middleware(crate::http::middleware::secure_upload_csrf);
    route
        .post("/erp/juridico/certificados/a1", law::filing_credentials::enroll_a1)
        .middleware(Throttle::per_minute(10).bucket("certificate-enroll"))
        .middleware(limit_secure_upload(1))
        .middleware(crate::http::middleware::secure_upload_csrf);
    route.post(
        "/erp/juridico/certificados/{id}/revogar",
        law::filing_credentials::revoke,
    );
    route
        .post(
            "/erp/juridico/certificados/homologacao",
            law::filing_credentials::homologation_probe,
        )
        .middleware(Throttle::per_minute(5).bucket("court-homologation"));
}

fn court_calendar_deadline(route: &mut Router) {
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
}

fn law_cases_routes(route: &mut Router) {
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
}

fn hearings_expert_examinations(route: &mut Router) {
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
}

fn legal_authority_routes(route: &mut Router) {
    // Official STF/STJ legal-authority corpus (#215, ADR 0080): read-only staff views.
    route.get("/erp/juridico/autoridades", law::legal_authorities::index);
    route.get("/erp/juridico/autoridades/{id}", law::legal_authorities::show);
    // Versioned federal legislation corpus (#216, ADR 0081): read-only staff views.
    route.get("/erp/juridico/legislacao", law::federal_legislation::index);
    route.get("/erp/juridico/legislacao/{id}", law::federal_legislation::show);
}
