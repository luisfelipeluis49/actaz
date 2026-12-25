//! The client's invoices: the list, the document the firm sends, and its PDF (#519, ADR 0058, ADR 0099).

use laravel::inertia::{Page, props};
use laravel::prelude::*;
use serde_json::json;

use super::cases::portal_page;
use super::{ClientMeta, PortalClient, PortalFirmView, enforce_client_download_limit};
use crate::http::handlers::erp::invoicing::{Reader, client_document, draw_pdf, invoice_data, pdf_response};
use crate::services::pdf::PdfRenderer;
use crate::services::portal;

pub async fn list_invoices(PortalClient(client): PortalClient) -> laravel::Result<Page> {
    let invoices = portal::invoices_for_client(client.firm.id, client.contact.id).await?;
    Ok(portal_page(
        "Portal/Invoices",
        props! {
            firm => PortalFirmView::from(&client.firm),
            contact_name => client.contact.name.clone(),
            invoices => invoices,
        },
    ))
}

pub async fn show_invoice(
    PortalClient(client): PortalClient,
    meta: ClientMeta,
    Params(public_id): Params<String>,
) -> laravel::Result<Page> {
    let (firm_id, contact_id) = (client.firm.id, client.contact.id);
    let released = portal::find_released_invoice(firm_id, contact_id, &public_id).await?;
    let document = client_document(Reader::Client, firm_id, released.invoice_id).await?;
    let listed = portal::invoices_for_client(firm_id, contact_id).await?;
    let standing = listed.into_iter().find(|row| row.public_id == public_id);
    portal::record_invoice_view(firm_id, contact_id, &public_id, "portal.invoice.viewed", meta.as_pair()).await?;
    Ok(portal_page(
        "Portal/InvoiceShow",
        props! {
            firm => PortalFirmView::from(&client.firm),
            contact_name => client.contact.name.clone(),
            invoice => invoice_data(&document),
            standing => standing.map(|row| json!({ "state": row.state, "open_cents": row.open_cents })),
            pdf_url => format!("/portal/faturas/{public_id}/pdf"),
            items => document.lines,
            parties => document.parties,
            payment => document.payment,
        },
    ))
}

pub async fn download_invoice(
    PortalClient(client): PortalClient,
    meta: ClientMeta,
    Params(public_id): Params<String>,
    renderer: Inject<dyn PdfRenderer>,
) -> laravel::Result<Response> {
    let (firm_id, contact_id) = (client.firm.id, client.contact.id);
    let released = portal::find_released_invoice(firm_id, contact_id, &public_id).await?;
    enforce_client_download_limit(firm_id, contact_id).await?;
    let document = client_document(Reader::Client, firm_id, released.invoice_id).await?;
    let bytes = draw_pdf(&*renderer, &document).await?;
    portal::record_invoice_view(
        firm_id,
        contact_id,
        &public_id,
        "portal.invoice.downloaded",
        meta.as_pair(),
    )
    .await?;
    Ok(pdf_response(document.file_name(), bytes))
}
