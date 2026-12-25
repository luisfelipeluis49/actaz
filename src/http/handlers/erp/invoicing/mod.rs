//! Consolidated invoicing routes (#45).
use laravel::prelude::*;

mod client;
mod client_lines;
mod client_pdf;
mod draft;
mod draft_items;
mod helpers;
mod items;
mod lifecycle;
mod list;
mod nfse;
mod nfse_exits;
mod nfse_messages;
mod nfse_settings_form;
mod portal;
use client::*;
use client_pdf::client_pdf;
use draft::*;
use helpers::*;
use items::*;
use lifecycle::*;
use list::*;

// The portal shows the same document to the client (ADR 0058).
pub(in crate::http::handlers) use client::{client_document, invoice_data};
pub(in crate::http::handlers) use client_lines::Reader;
pub(in crate::http::handlers) use client_pdf::{draw_pdf, pdf_response};

pub(super) const PATH: &str = "/erp/financeiro/faturamento";

pub fn routes(route: &mut Router) {
    route.get(PATH, index);
    route.get("/erp/financeiro/faturamento.csv", export_csv);
    route.patch("/erp/financeiro/faturamento/configuracoes", update_iss_settings);
    route.patch(
        "/erp/financeiro/faturamento/clientes/{client_id}/simples",
        update_client_simples,
    );
    route.patch(
        "/erp/financeiro/faturamento/clientes/{client_id}/pagador",
        update_payer_answers,
    );
    route.post(PATH, store_draft);
    route.delete("/erp/financeiro/faturamento/{id}", destroy_draft);
    route.post("/erp/financeiro/faturamento/{id}/itens/tempo", add_time_item);
    route.post("/erp/financeiro/faturamento/{id}/itens/despesas", add_expense_item);
    route.post("/erp/financeiro/faturamento/{id}/itens/manuais", add_manual_item);
    route.delete("/erp/financeiro/faturamento/{id}/itens/{item_id}", remove_draft_item);
    route.patch(
        "/erp/financeiro/faturamento/{id}/itens/{item_id}/texto",
        update_item_text,
    );
    route.patch(
        "/erp/financeiro/faturamento/{id}/itens/{item_id}/despesa",
        refresh_expense_item,
    );
    route.patch(
        "/erp/financeiro/faturamento/{id}/retencao-digitada",
        update_typed_withholding,
    );
    route.post("/erp/financeiro/faturamento/{id}/emissao", emit);
    route.post("/erp/financeiro/faturamento/{id}/cancelamentos", cancel);
    route.patch("/erp/financeiro/faturamento/{id}/nsfe", update_nsfe);
    route.get("/erp/financeiro/faturamento/{id}/nsfe.xml", download_nsfe_xml);
    route.get("/erp/financeiro/faturamento/{id}/cliente", client_view);
    route.get("/erp/financeiro/faturamento/{id}/cliente.pdf", client_pdf);
    route.put("/erp/financeiro/faturamento/{id}/portal", portal::update_portal);
    nfse::routes(route);
    nfse_exits::routes(route);
}
