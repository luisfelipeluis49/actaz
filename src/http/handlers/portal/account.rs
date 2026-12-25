use crate::services::portal::{self};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Serialize;

use super::{PortalClient, PortalFirmView, clear_portal_session_cookie, request_ip, request_ua};

pub async fn logout(PortalClient(client): PortalClient, request: Request) -> laravel::Result<Response> {
    let ip = request_ip(&request);
    let ua = request_ua(&request);
    portal::logout_session(&client, ip.as_deref(), ua.as_deref()).await?;
    inertia::clear_history()?;

    Ok(Redirect::to("/portal/entrar")
        .with_cookie(clear_portal_session_cookie())
        .with("status", "Sessão encerrada.")
        .into_response())
}

pub async fn logout_everywhere(PortalClient(client): PortalClient, request: Request) -> laravel::Result<Response> {
    let ip = request_ip(&request);
    let ua = request_ua(&request);
    portal::logout_everywhere(&client, ip.as_deref(), ua.as_deref()).await?;
    inertia::clear_history()?;

    Ok(Redirect::to("/portal/entrar")
        .with_cookie(clear_portal_session_cookie())
        .with("status", "Todas as sessões do portal foram encerradas.")
        .into_response())
}

#[laravel::input]
#[validate(anyone)]
pub struct PortalDataSubjectRequestInput {
    #[validate(required)]
    pub request_type: String,
}

#[derive(Serialize)]
struct PortalLgpdRequestView {
    id: i64,
    request_type: String,
    received_on: laravel::time::civil::Date,
    due_on: laravel::time::civil::Date,
    status: String,
    response_text: Option<String>,
    response_sent_at: Option<i64>,
    /// What the firm answered while the request still waits, until the final answer is there.
    interim_text: Option<String>,
    export_status: Option<String>,
    export_expires_at: Option<i64>,
    can_download_export: bool,
}

fn lgpd_request_view(r: crate::models::DataSubjectRequest, now: Timestamp) -> PortalLgpdRequestView {
    let can_download = r.channel == "client_portal"
        && r.export_status.as_deref() == Some("ready")
        && r.export_expires_at.is_some_and(|exp| exp > now);
    let response_text = if r.response_sent_at.is_some() && r.response_channel.as_deref() == Some("portal") {
        r.response_text_encrypted.as_ref().map(|t| t.as_str().to_string())
    } else {
        None
    };
    let interim_text = r
        .interim_response_encrypted
        .as_ref()
        .filter(|_| r.channel == "client_portal" && r.response_sent_at.is_none())
        .map(|text| text.as_str().to_string());
    PortalLgpdRequestView {
        id: r.id,
        request_type: r.request_type,
        received_on: r.received_on,
        due_on: r.due_on,
        status: r.status,
        response_text,
        response_sent_at: r.response_sent_at.map(|t| t.as_second()),
        interim_text,
        export_status: r.export_status,
        export_expires_at: r.export_expires_at.map(|t| t.as_second()),
        can_download_export: can_download,
    }
}

pub async fn my_data(PortalClient(client): PortalClient) -> laravel::Result<Page> {
    let now = laravel::now().timestamp();
    let rows = crate::models::DataSubjectRequest::query()
        .filter(
            crate::models::DataSubjectRequest::firm_id.eq(client.firm.id)
                & crate::models::DataSubjectRequest::contact_id.eq(Some(client.contact.id)),
        )
        .order_by(crate::models::DataSubjectRequest::id.desc())
        .get()
        .await?;

    let requests = rows.into_iter().map(|r| lgpd_request_view(r, now)).collect::<Vec<_>>();

    Ok(inertia::render(
        "Portal/MyData",
        props! {
            firm => PortalFirmView::from(&client.firm),
            contact_name => client.contact.name.clone(),
            contact_email => client.contact.email.clone(),
            requests,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

pub async fn store_my_data_request(
    PortalClient(client): PortalClient,
    Valid(input): Valid<PortalDataSubjectRequestInput>,
) -> laravel::Result<Redirect> {
    let data_request =
        crate::services::lgpd_requests::create_portal_request(client.firm.id, client.contact.id, &input.request_type)
            .await?;
    crate::services::notifications::client_activity::notify_lgpd_request(&data_request).await;

    Ok(Redirect::to("/portal/meus-dados").with(
        "status",
        "Solicitação registrada. Prazo legal de resposta: até 15 dias.",
    ))
}

pub async fn download_my_data_export(
    PortalClient(client): PortalClient,
    Params(id): Params<i64>,
) -> laravel::Result<Response> {
    let req = crate::models::DataSubjectRequest::query()
        .filter(
            crate::models::DataSubjectRequest::firm_id.eq(client.firm.id)
                & crate::models::DataSubjectRequest::id.eq(id)
                & crate::models::DataSubjectRequest::contact_id.eq(Some(client.contact.id))
                & crate::models::DataSubjectRequest::channel.eq("client_portal"),
        )
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    let bytes = crate::services::lgpd_requests::download_export(client.firm.id, req.id, "portal_client", None).await?;
    let filename = format!("meus-dados-lgpd-{}.zip", req.id);
    Ok(laravel::http::Download::new(&filename, bytes)
        .content_type("application/zip")
        .with_headers([
            ("content-disposition", format!("attachment; filename=\"{filename}\"")),
            ("x-content-type-options", "nosniff".to_owned()),
            ("cache-control", "private, no-store".to_owned()),
        ])
        .into_response())
}
