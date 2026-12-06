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

fn callback_redirect_uri(request: &Request) -> String {
    let origin = request.origin();
    let base = origin.trim_end_matches('/');
    if base.is_empty() {
        format!("http://localhost:8000{CALLBACK_PATH}")
    } else {
        format!("{base}{CALLBACK_PATH}")
    }
}

async fn fetch_browse_data(
    connector: &MicrosoftGraphConnector,
    token: &str,
    drive_id: Option<&str>,
    folder_id: Option<&str>,
    search_q: Option<&str>,
) -> Result<(Vec<ExternalDrive>, Vec<ExternalItem>), ConnectorError> {
    let drives = connector.list_drives(token).await?;
    let items = connector.list_items(token, drive_id, folder_id, search_q).await?;
    Ok((drives, items))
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

    let connection = if configured {
        ConnectorConnection::query()
            .filter(
                ConnectorConnection::firm_id.eq(ctx.firm.id)
                    & ConnectorConnection::user_id.eq(user.id)
                    & ConnectorConnection::provider.eq(PROVIDER_MICROSOFT_365),
            )
            .first()
            .await?
    } else {
        None
    };

    let mut connection_status = match &connection {
        None => "disconnected",
        Some(c) if c.status == STATUS_CONNECTED => "connected",
        Some(_) => STATUS_RECONNECT_REQUIRED,
    };
    let account_label = connection
        .as_ref()
        .and_then(|c| c.account_label_encrypted.as_ref())
        .map(|enc| enc.as_str().to_string());

    let drive_id = query.drive_id.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let folder_id = query.folder_id.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let search_q = query.q.as_deref().map(str::trim).filter(|s| !s.is_empty());

    let mut drives: Vec<ExternalDrive> = Vec::new();
    let mut items: Vec<ExternalItem> = Vec::new();
    let mut browse_error: Option<String> = None;

    if configured && connection_status == "connected" {
        let transport_arc: Arc<dyn ConnectorTransport> = transport.into();
        match oauth::get_valid_access_token(transport_arc.as_ref(), &ms_config, ctx.firm.id, user.id).await {
            Ok(token) => {
                let connector = MicrosoftGraphConnector::new(Arc::clone(&transport_arc));
                match fetch_browse_data(&connector, &token, drive_id, folder_id, search_q).await {
                    Ok((d, list)) => {
                        drives = d;
                        items = list;
                    }
                    Err(ConnectorError::Unauthorized | ConnectorError::ReconnectRequired) => {
                        match oauth::force_refresh_access_token(
                            transport_arc.as_ref(),
                            &ms_config,
                            ctx.firm.id,
                            user.id,
                        )
                        .await
                        {
                            Ok(new_token) => {
                                match fetch_browse_data(&connector, &new_token, drive_id, folder_id, search_q).await {
                                    Ok((d, list)) => {
                                        drives = d;
                                        items = list;
                                    }
                                    Err(ConnectorError::Unauthorized | ConnectorError::ReconnectRequired) => {
                                        let _ = oauth::mark_reconnect_required(ctx.firm.id, user.id).await;
                                        connection_status = STATUS_RECONNECT_REQUIRED;
                                    }
                                    Err(err) => browse_error = Some(err.to_string()),
                                }
                            }
                            Err(ConnectorError::ReconnectRequired) => {
                                connection_status = STATUS_RECONNECT_REQUIRED;
                            }
                            Err(err) => browse_error = Some(err.to_string()),
                        }
                    }
                    Err(err) => browse_error = Some(err.to_string()),
                }
            }
            Err(ConnectorError::ReconnectRequired) => {
                connection_status = STATUS_RECONNECT_REQUIRED;
            }
            Err(err) => browse_error = Some(err.to_string()),
        }
    }

    let cases: Vec<CaseOption> = if can_import {
        list_visible_cases_for_picker(&user, ctx.firm.id)
            .await?
            .into_iter()
            .map(|c| CaseOption {
                id: c.id,
                label: c.label,
            })
            .collect()
    } else {
        Vec::new()
    };

    let contacts: Vec<ContactOption> = if can_import && ContactPolicy::view_any(&user, ctx.firm.id).await {
        Contact::query()
            .filter(Contact::firm_id.eq(ctx.firm.id))
            .order_by(Contact::name.asc())
            .limit(100)
            .get()
            .await?
            .into_iter()
            .map(|c| ContactOption { id: c.id, name: c.name })
            .collect()
    } else {
        Vec::new()
    };

    Ok(inertia::render(
        "Erp/Law/ExternalFiles",
        props! {
            firm => serde_json::json!({ "id": ctx.firm.id, "name": ctx.firm.name }),
            configured => configured,
            connection_status => connection_status,
            account_label => account_label,
            drives => drives,
            items => items,
            selected_drive_id => drive_id,
            selected_folder_id => folder_id,
            search_query => search_q,
            browse_error => browse_error,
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

    let session = request
        .extension::<laravel::session::Session>()
        .cloned()
        .ok_or_else(|| laravel::abort(500))?;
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
    let session = request
        .extension::<laravel::session::Session>()
        .cloned()
        .ok_or_else(|| laravel::abort(500))?;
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

    if let Some(case_id) = input.legal_case_id {
        let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
        if !LegalCasePolicy::view(&user, &legal_case).await {
            return Err(laravel::abort(404));
        }
    }

    if let Some(contact_id) = input.contact_id {
        if !ContactPolicy::view_any(&user, ctx.firm.id).await {
            return Err(laravel::abort(404));
        }
        let exists = Contact::query()
            .filter(Contact::firm_id.eq(ctx.firm.id) & Contact::id.eq(contact_id))
            .exists()
            .await?;
        if !exists {
            return Err(laravel::abort(404));
        }
    }

    let transport_arc: Arc<dyn ConnectorTransport> = transport.into();
    let access_token =
        match oauth::get_valid_access_token(transport_arc.as_ref(), &ms_config, ctx.firm.id, user.id).await {
            Ok(token) => token,
            Err(err) => return Err(field_error("drive_id", &err.to_string())),
        };

    let connector = MicrosoftGraphConnector::new(transport_arc);
    let item = match connector
        .get_item(&access_token, input.drive_id.trim(), input.item_id.trim())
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
        .download_bytes(&access_token, &item.drive_id, &item.item_id, MAX_DOCUMENT_BYTES)
        .await
    {
        Ok(b) => b,
        Err(ConnectorError::TooLarge) => return Err(field_error("item_id", "O documento deve ter até 10 MB.")),
        Err(ConnectorError::NotFound) => return Err(laravel::abort(404)),
        Err(err) => return Err(field_error("item_id", &err.to_string())),
    };

    let (doc, created_new) = vault::import_external_bytes(
        ctx.firm.id,
        NewDocument {
            title: &input.title,
            kind: &input.kind,
            legal_case_id: input.legal_case_id,
            contact_id: input.contact_id,
            uploaded_by_id: Some(user.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        ExternalSource {
            connector: PROVIDER_MICROSOFT_365,
            drive_id: &item.drive_id,
            item_id: &item.item_id,
            etag: item.etag.as_deref(),
        },
        bytes,
    )
    .await?;

    if created_new {
        let _ = ConnectorAuditLog::record(
            ctx.firm.id,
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

    let message = if created_new {
        "Arquivo importado para o Cofre com sucesso."
    } else {
        "Arquivo já importado anteriormente para o Cofre."
    };
    Ok(Redirect::to(BASE_PATH).with("status", message))
}
