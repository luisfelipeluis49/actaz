use laravel::prelude::*;

use crate::http::handlers::{agenda, erp};

pub(super) fn routes(route: &mut Router) {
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
    erp::reports::routes(route);
    erp::finance::routes(route);
    erp::finance_books::routes(route);
    erp::client_funds::routes(route);
    erp::invoicing::routes(route);
    erp::expenses::routes(route);
    erp::payment_charges::routes(route);
    erp::capture::routes(route);
    route.get("/erp/crm/contratos", || async { Redirect::to("/erp/crm/contacts") });
}
