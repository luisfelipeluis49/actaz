use laravel::http::middleware::Throttle;
use laravel::prelude::*;

use crate::http::handlers::law;

pub(super) fn routes(route: &mut Router) {
    sealed_cases_court(route);
    lifting_secrecy_releasing(route);
    law_secrecy_routes(route);
    domicilio_judicial_eletronico(route);
    law_secrecy_routes_2(route);
    law_secrecy_routes_3(route);
    law_secrecy_routes_4(route);
    legal_calculators(route);
    public_data_extraction(route);
}

fn sealed_cases_court(route: &mut Router) {
    // Sealed cases and court credentials vault (#28)
    route.post("/erp/juridico/cases/{id}/membros", law::case_members::store);
    route.delete("/erp/juridico/cases/{id}/membros/{user_id}", law::case_members::destroy);
    route.put("/erp/juridico/cases/{id}/sigilo-estrito", law::strict_seals::update);
    route.put("/erp/juridico/cases/{id}/desfecho", law::case_outcomes::update);
}

fn lifting_secrecy_releasing(route: &mut Router) {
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
}

fn law_secrecy_routes(route: &mut Router) {
    route
        .post(
            "/erp/juridico/cofre/{id}/revelacao",
            law::court_credential_reveals::store,
        )
        .middleware(Throttle::per_minute(10));
}

fn domicilio_judicial_eletronico(route: &mut Router) {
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
}

fn law_secrecy_routes_2(route: &mut Router) {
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
}

fn law_secrecy_routes_3(route: &mut Router) {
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
}

fn law_secrecy_routes_4(route: &mut Router) {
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
}

fn legal_calculators(route: &mut Router) {
    // Legal calculators (#69, ADR 0070): pure computation, nothing stored
    route.get("/erp/juridico/calculadoras", law::calculators::index);
    route.post("/erp/juridico/calculadoras/correcao", law::calculators::correction);
    route.post(
        "/erp/juridico/calculadoras/verbas-rescisorias",
        law::calculators::severance,
    );
    route.post("/erp/juridico/calculadoras/honorarios", law::calculators::fee);
    route.post("/erp/juridico/calculadoras/parcelas", law::calculators::installments);
}

fn public_data_extraction(route: &mut Router) {
    // Public data extraction and monitoring (#70, ADR 0073)
    route.get("/erp/juridico/monitoramento", law::process_monitoring::index);
    route.post("/erp/juridico/monitoramento", law::process_monitoring::enable);
    route.post(
        "/erp/juridico/monitoramento/{id}/desativar",
        law::process_monitoring::disable,
    );
    route.post(
        "/erp/juridico/cases/{case_id}/andamentos/{id}/leitura",
        law::process_monitoring::read,
    );
    route.post(
        "/erp/juridico/cases/{case_id}/andamentos/{id}/triagem",
        law::process_monitoring::triage,
    );
    route.post(
        "/erp/juridico/cases/{id}/monitoramento-sigiloso/autorizar",
        law::process_monitoring::authorize_sealed,
    );
    route.post(
        "/erp/juridico/cases/{id}/monitoramento-sigiloso/revogar",
        law::process_monitoring::revoke_sealed,
    );
    // Jurimetrics (#71, ADR 0071): historical outcome statistics, no model
    route.get("/erp/juridico/jurimetria", law::jurimetrics::index);
}
