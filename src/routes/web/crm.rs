use laravel::prelude::*;

use crate::http::handlers::{agenda, erp, record_options};

pub(super) fn routes(route: &mut Router) {
    shared_agenda_tasks(route);
    record_options::routes(route);
    crm_modules(route);
    crm_routes(route);
}

fn shared_agenda_tasks(route: &mut Router) {
    // Shared Agenda & Tasks board (CRM, Jurídico and ADM)
    agenda::routes(route);
}

fn crm_modules(route: &mut Router) {
    // CRM modules
    erp::funnel::routes(route);
    erp::intake_checklists::routes(route);
    erp::proposals::routes(route);
    erp::timesheets::routes(route);
    erp::contacts::routes(route);
    erp::portal::routes(route);
    erp::portal_releases::routes(route);
    erp::whatsapp::routes(route);
    erp::follow_ups::routes(route);
    erp::crm_reports::routes(route);
    erp::reports::routes(route);
    erp::finance::routes(route);
    erp::finance_books::routes(route);
    erp::client_funds::routes(route);
    erp::invoicing::routes(route);
    erp::expenses::routes(route);
    erp::payment_charges::routes(route);
}

fn crm_routes(route: &mut Router) {
    erp::capture::routes(route);
    erp::search::routes(route);
    route.get("/erp/crm/contratos", || async { Redirect::to("/erp/crm/contacts") });
}
