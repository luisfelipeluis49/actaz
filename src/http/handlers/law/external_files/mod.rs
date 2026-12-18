//! External files ("Arquivos externos") — Microsoft 365 browse/search & Vault import (#58, ADR 0053).

use std::sync::Arc;

use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::{Rule, Rules, ValidatesRequest};
use serde::Serialize;

use crate::config::services::MicrosoftConnector;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::http::middleware::secure_upload_csrf;
use crate::models::connector::{
    AUDIT_EVENT_IMPORT, ConnectorAuditLog, ConnectorConnection, ConnectorPolicy, PROVIDER_MICROSOFT_365,
    STATUS_CONNECTED, STATUS_RECONNECT_REQUIRED,
};
use crate::models::{Contact, ContactPolicy, LegalCase, LegalCasePolicy, User, VaultDocumentPolicy};
use crate::services::agent_runtime::list_visible_cases_for_picker;
use crate::services::connectors::microsoft::MicrosoftGraphConnector;
use crate::services::connectors::{
    ConnectorError, ConnectorTransport, DocumentConnector, ExternalDrive, ExternalItem, effective_microsoft_enabled,
    oauth,
};
use crate::services::crm_funnel::field_error;
use crate::services::vault::{self, DOCUMENT_KINDS, ExternalSource, MAX_DOCUMENT_BYTES, NewDocument};

const BASE_PATH: &str = "/erp/juridico/arquivos-externos";
const CALLBACK_PATH: &str = "/erp/juridico/arquivos-externos/callback";

mod browse;

use browse::browse_state;

pub fn routes(route: &mut Router) {
    route.get(BASE_PATH, index);
    route.post("/erp/juridico/arquivos-externos/conectar", connect);
    route.get(CALLBACK_PATH, callback);
    route.post("/erp/juridico/arquivos-externos/desconectar", disconnect);
    route
        .post("/erp/juridico/arquivos-externos/importar", import)
        .middleware(secure_upload_csrf);
}

#[laravel::query]
struct BrowseQuery {
    drive_id: Option<String>,
    folder_id: Option<String>,
    q: Option<String>,
}

#[laravel::query]
struct CallbackQuery {
    state: Option<String>,
    code: Option<String>,
    error: Option<String>,
}

#[laravel::input]
#[serde(deny_unknown_fields)]
struct ImportInput {
    drive_id: String,
    item_id: String,
    title: String,
    kind: String,
    legal_case_id: Option<i64>,
    contact_id: Option<i64>,
}

impl ValidatesRequest for ImportInput {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        Ok(request.user::<User>().await?.is_some())
    }

    async fn rules(&self, _request: &Request, rules: Rules) -> laravel::Result<Rules> {
        Ok(rules
            .field("drive_id", [Rule::required().message("Informe o drive de origem.")])
            .field("item_id", [Rule::required().message("Informe o arquivo de origem.")])
            .field(
                "title",
                [
                    Rule::required().message("Informe o título do documento."),
                    Rule::max_length(255).message("O título deve ter até 255 caracteres."),
                ],
            )
            .field("kind", [Rule::required().message("Selecione o tipo de documento.")]))
    }
}

#[derive(Serialize)]
struct CaseOption {
    id: i64,
    label: String,
}

#[derive(Serialize)]
struct ContactOption {
    id: i64,
    name: String,
}

fn request_session(request: &Request) -> laravel::Result<laravel::session::Session> {
    request
        .extension::<laravel::session::Session>()
        .cloned()
        .ok_or_else(|| laravel::abort(500))
}

fn callback_redirect_uri(request: &Request) -> String {
    let origin = request.origin();
    let base = origin.trim_end_matches('/');
    if base.is_empty() {
        format!("http://localhost:8000{CALLBACK_PATH}")
    } else {
        format!("{base}{CALLBACK_PATH}")
    }
}

async fn index(
    Authenticated(user): Authenticated<User>,
    ms_config: Section<MicrosoftConnector>,
    transport: Inject<dyn ConnectorTransport>,
    Query(query): Query<BrowseQuery>,
) -> laravel::Result<Page> {
    Box::pin(index_inner(user, ms_config, transport, query)).await
}

async fn index_inner(
    user: User,
    ms_config: Section<MicrosoftConnector>,
    transport: Inject<dyn ConnectorTransport>,
    query: BrowseQuery,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(ConnectorPolicy::use_connectors, ctx.firm.id).await?;

    let configured = effective_microsoft_enabled(&ms_config, Some(&ctx.firm));
    let can_import = VaultDocumentPolicy::upload(&user, &ctx.firm.id).await;
    let state = browse_state(&user, ctx.firm.id, configured, &ms_config, transport.into(), &query).await?;
    let cases = case_options(&user, ctx.firm.id, can_import).await?;
    let contacts = contact_options(&user, ctx.firm.id, can_import).await?;
    Ok(inertia::render(
        "Erp/Law/ExternalFiles",
        props! {
            firm => serde_json::json!({ "id": ctx.firm.id, "name": ctx.firm.name }),
            configured => configured,
            connection_status => state.connection_status,
            account_label => state.account_label,
            drives => state.drives,
            items => state.items,
            selected_drive_id => state.drive_id,
            selected_folder_id => state.folder_id,
            search_query => state.search_q,
            browse_error => state.browse_error,
            can_import => can_import,
            cases => cases,
            contacts => contacts,
            kinds => DOCUMENT_KINDS,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

async fn case_options(user: &User, firm_id: i64, can_import: bool) -> laravel::Result<Vec<CaseOption>> {
    if !can_import {
        return Ok(Vec::new());
    }
    let cases = list_visible_cases_for_picker(user, firm_id).await?;
    Ok(cases
        .into_iter()
        .map(|c| CaseOption {
            id: c.id,
            label: c.label,
        })
        .collect())
}

async fn contact_options(user: &User, firm_id: i64, can_import: bool) -> laravel::Result<Vec<ContactOption>> {
    if !can_import || !ContactPolicy::view_any(user, firm_id).await {
        return Ok(Vec::new());
    }
    let contacts = Contact::query()
        .filter(Contact::firm_id.eq(firm_id))
        .order_by(Contact::name.asc())
        .limit(100)
        .get()
        .await?;
    Ok(contacts
        .into_iter()
        .map(|c| ContactOption { id: c.id, name: c.name })
        .collect())
}

async fn connect(
    Authenticated(user): Authenticated<User>,
    ms_config: Section<MicrosoftConnector>,
    request: Request,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(ConnectorPolicy::use_connectors, ctx.firm.id).await?;

    if !effective_microsoft_enabled(&ms_config, Some(&ctx.firm)) {
        return Ok(Redirect::to(BASE_PATH)
            .with("status", "Conector Microsoft 365 não configurado para este escritório.")
            .into_response());
    }

    let session = request_session(&request)?;
    let redirect_uri = callback_redirect_uri(&request);
    let url = oauth::start_microsoft_oauth(&ms_config, ctx.firm.id, user.id, &session.id(), &redirect_uri)
        .await
        .map_err(|_| laravel::abort(500))?;

    if request.header("x-inertia").is_some() {
        return Ok(inertia::location(&url)?.into_response());
    }
    Ok(Redirect::to(&url).into_response())
}

async fn callback(
    Authenticated(user): Authenticated<User>,
    ms_config: Section<MicrosoftConnector>,
    transport: Inject<dyn ConnectorTransport>,
    Query(query): Query<CallbackQuery>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(ConnectorPolicy::use_connectors, ctx.firm.id).await?;

    if !effective_microsoft_enabled(&ms_config, Some(&ctx.firm)) {
        return Ok(Redirect::to(BASE_PATH).with("status", "Conector Microsoft 365 não configurado."));
    }

    if query.error.is_some() {
        return Ok(Redirect::to(BASE_PATH).with("status", "Conexão com a Microsoft cancelada ou negada."));
    }

    let state = query.state.as_deref().unwrap_or("");
    let code = query.code.as_deref().unwrap_or("");
    let session = request_session(&request)?;
    let redirect_uri = callback_redirect_uri(&request);
    let transport_arc: Arc<dyn ConnectorTransport> = transport.into();
    match oauth::complete_microsoft_oauth(
        transport_arc.as_ref(),
        &ms_config,
        ctx.firm.id,
        user.id,
        &session.id(),
        &redirect_uri,
        state,
        code,
    )
    .await
    {
        Ok(_) => Ok(Redirect::to(BASE_PATH).with("status", "Conta Microsoft 365 conectada com sucesso.")),
        Err(ConnectorError::InvalidState) => Err(laravel::abort_with(400, "Estado OAuth inválido ou expirado.")),
        Err(err) => Ok(Redirect::to(BASE_PATH).with("status", err.to_string())),
    }
}

async fn disconnect(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(ConnectorPolicy::use_connectors, ctx.firm.id).await?;

    oauth::disconnect_microsoft(ctx.firm.id, user.id).await?;
    Ok(Redirect::to(BASE_PATH).with("status", "Conta Microsoft 365 desconectada."))
}

async fn import(
    Authenticated(user): Authenticated<User>,
    ms_config: Section<MicrosoftConnector>,
    transport: Inject<dyn ConnectorTransport>,
    Valid(input): Valid<ImportInput>,
) -> laravel::Result<Redirect> {
    Box::pin(import_inner(user, ms_config, transport, input)).await
}

async fn import_inner(
    user: User,
    ms_config: Section<MicrosoftConnector>,
    transport: Inject<dyn ConnectorTransport>,
    input: ImportInput,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(ConnectorPolicy::use_connectors, ctx.firm.id).await?;
    user.authorize(VaultDocumentPolicy::upload, &ctx.firm.id).await?;

    if !effective_microsoft_enabled(&ms_config, Some(&ctx.firm)) {
        return Err(field_error(
            "drive_id",
            "Conector Microsoft 365 não configurado para este escritório.",
        ));
    }

    authorize_import_links(&user, ctx.firm.id, &input).await?;
    let transport_arc: Arc<dyn ConnectorTransport> = transport.into();
    let token = oauth::get_valid_access_token(transport_arc.as_ref(), &ms_config, ctx.firm.id, user.id)
        .await
        .map_err(|err| field_error("drive_id", &err.to_string()))?;
    let connector = MicrosoftGraphConnector::new(transport_arc);
    let created_new = import_file(&user, ctx.firm.id, &connector, &token, &input).await?;
    let message = if created_new {
        "Arquivo importado para o Cofre com sucesso."
    } else {
        "Arquivo já importado anteriormente para o Cofre."
    };
    Ok(Redirect::to(BASE_PATH).with("status", message))
}

/// Downloads the chosen file into the Vault; returns whether a new document was created.
async fn import_file(
    user: &User,
    firm_id: i64,
    connector: &MicrosoftGraphConnector,
    token: &str,
    input: &ImportInput,
) -> laravel::Result<bool> {
    let (item, bytes) = fetch_import_file(connector, token, input).await?;
    let new_document = NewDocument {
        title: &input.title,
        kind: &input.kind,
        legal_case_id: input.legal_case_id,
        contact_id: input.contact_id,
        uploaded_by_id: Some(user.id),
        retention_obligation: false,
        source_filing_proof_id: None,
        record_upload: true,
    };
    let source = ExternalSource {
        connector: PROVIDER_MICROSOFT_365,
        drive_id: &item.drive_id,
        item_id: &item.item_id,
        etag: item.etag.as_deref(),
    };
    let (doc, created_new) = vault::import_external_bytes(firm_id, new_document, source, bytes).await?;
    if created_new {
        let _ = ConnectorAuditLog::record(
            firm_id,
            user.id,
            PROVIDER_MICROSOFT_365,
            AUDIT_EVENT_IMPORT,
            Some(item.drive_id),
            Some(item.item_id),
            item.etag,
            Some(doc.id),
        )
        .await;
    }
    Ok(created_new)
}

/// The linked case and contact must exist and be visible to the importing user.
async fn authorize_import_links(user: &User, firm_id: i64, input: &ImportInput) -> laravel::Result<()> {
    if let Some(case_id) = input.legal_case_id {
        let legal_case = LegalCase::find_visible(user.id, firm_id, case_id).await?;
        if !LegalCasePolicy::view(user, &legal_case).await {
            return Err(laravel::abort(404));
        }
    }
    let Some(contact_id) = input.contact_id else {
        return Ok(());
    };
    if !ContactPolicy::view_any(user, firm_id).await {
        return Err(laravel::abort(404));
    }
    let exists = Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::id.eq(contact_id))
        .exists()
        .await?;
    if exists { Ok(()) } else { Err(laravel::abort(404)) }
}

/// Looks the item up, checks it is a file of acceptable size and downloads it.
async fn fetch_import_file(
    connector: &MicrosoftGraphConnector,
    token: &str,
    input: &ImportInput,
) -> laravel::Result<(ExternalItem, Vec<u8>)> {
    let item = match connector
        .get_item(token, input.drive_id.trim(), input.item_id.trim())
        .await
    {
        Ok(item) => item,
        Err(ConnectorError::NotFound) => return Err(laravel::abort(404)),
        Err(err) => return Err(field_error("item_id", &err.to_string())),
    };
    if item.is_folder {
        return Err(field_error("item_id", "Selecione um arquivo, não uma pasta."));
    }
    if let Some(size) = item.size_bytes
        && (size <= 0 || size as usize > MAX_DOCUMENT_BYTES)
    {
        return Err(field_error("item_id", "O documento deve ter até 10 MB."));
    }
    let bytes = match connector
        .download_bytes(token, &item.drive_id, &item.item_id, MAX_DOCUMENT_BYTES)
        .await
    {
        Ok(b) => b,
        Err(ConnectorError::TooLarge) => return Err(field_error("item_id", "O documento deve ter até 10 MB.")),
        Err(ConnectorError::NotFound) => return Err(laravel::abort(404)),
        Err(err) => return Err(field_error("item_id", &err.to_string())),
    };
    Ok((item, bytes))
}
