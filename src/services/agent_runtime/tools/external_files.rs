//! Arquivos externos: files in the user's Microsoft 365, by metadata only.

use std::sync::Arc;

use crate::config::services::MicrosoftConnector;
use crate::models::Firm;
use crate::models::agent_runtime::PROPOSAL_KIND_IMPORT_EXTERNAL_FILE;
use crate::models::connector::{AUDIT_EVENT_AGENT_SEARCH, ConnectorAuditLog, ConnectorPolicy, PROVIDER_MICROSOFT_365};
use crate::services::agent_runtime::proposals::ImportExternalFileProposalPayload;
use crate::services::connectors::microsoft::MicrosoftGraphConnector;
use crate::services::connectors::{
    ConnectorError, DocumentConnector, ExternalItem, NoNetworkConnectorTransport, ReqwestConnectorTransport,
    effective_microsoft_enabled, oauth,
};
use crate::services::vault::DOCUMENT_KINDS;

use super::propose::{PreparedProposal, payload_json, title_arg};
use super::*;

pub(super) const TOOLS: &[ToolSpec] = &[
    ToolSpec {
        name: "buscar_arquivos_externos",
        title: "Buscando arquivos no Microsoft 365",
        description: "Busca arquivos externos no Microsoft 365 (OneDrive/SharePoint) conectados pelo usuário, retornando apenas metadados.",
        input_schema: search_schema,
        effect: ToolEffect::Read,
        permission: Some("conectores.usar"),
        module: "arquivos_externos",
        run: |ctx, args| Box::pin(search(ctx, args)),
    },
    ToolSpec {
        name: "propose_import_external_file",
        title: "Preparando a importação de um arquivo para aprovação",
        description: "Propõe importar um arquivo externo do Microsoft 365 para o Cofre (requer aprovação humana).",
        input_schema: import_schema,
        effect: ToolEffect::Propose,
        permission: Some("conectores.usar"),
        module: "arquivos_externos",
        run: |ctx, args| Box::pin(propose_import(ctx, args)),
    },
];

fn search_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "query": { "type": "string", "description": "Termo de busca pelo nome do arquivo" },
            "drive_id": { "type": "string", "description": "ID opcional da biblioteca/drive" }
        },
        "required": ["query"]
    })
}

async fn search(ctx: &ToolContext<'_>, args: &Value) -> ToolResult {
    if !ConnectorPolicy::use_connectors(ctx.user, ctx.firm_id).await {
        return Err(denied_output("Permissão conectores.usar necessária para buscar arquivos externos.").into());
    }
    let config = laravel::config();
    let ms_config = config.section::<MicrosoftConnector>();
    let firm = Firm::find(ctx.firm_id).await?;
    if !effective_microsoft_enabled(ms_config, firm.as_ref()) {
        return Err(disconnected_output(
            "not_configured",
            "Conector Microsoft 365 não configurado para este escritório.",
        )
        .into());
    }

    let query = str_arg(args, "query").ok_or_else(|| error_output("Informe o termo de busca."))?;
    let drive_id = str_arg(args, "drive_id");
    let items = list_files(ctx, ms_config, drive_id.as_deref(), &query).await?;
    audit_search(ctx, drive_id).await;

    let metadata: Vec<Value> = items.into_iter().take(25).map(file_entry).collect();
    Ok(ToolExecutionOutput::bare(
        "ok",
        json!({ "connected": true, "items": metadata }),
    ))
}

async fn list_files(
    ctx: &ToolContext<'_>,
    ms_config: &MicrosoftConnector,
    drive_id: Option<&str>,
    query: &str,
) -> Result<Vec<ExternalItem>, ToolStop> {
    let transport = transport_or_default(ctx.connector_transport.clone());
    let access_token = oauth::get_valid_access_token(transport.as_ref(), ms_config, ctx.firm_id, ctx.user.id)
        .await
        .map_err(token_error_output)?;
    let items = MicrosoftGraphConnector::new(transport)
        .list_items(&access_token, drive_id, None, Some(query))
        .await
        .map_err(list_error_output)?;
    Ok(items)
}

fn transport_or_default(given: Option<Arc<dyn ConnectorTransport>>) -> Arc<dyn ConnectorTransport> {
    match given {
        Some(transport) => transport,
        None if laravel::config().app.env == laravel::config::app::Environment::Testing => {
            Arc::new(NoNetworkConnectorTransport)
        }
        None => Arc::new(ReqwestConnectorTransport),
    }
}

async fn audit_search(ctx: &ToolContext<'_>, drive_id: Option<String>) {
    let _ = ConnectorAuditLog::record(
        ctx.firm_id,
        ctx.user.id,
        PROVIDER_MICROSOFT_365,
        AUDIT_EVENT_AGENT_SEARCH,
        drive_id,
        None,
        None,
        None,
    )
    .await;
}

fn disconnected_output(outcome: &'static str, message: &str) -> ToolExecutionOutput {
    ToolExecutionOutput::bare(outcome, json!({ "connected": false, "message": message }))
}

fn not_connected_output() -> ToolExecutionOutput {
    disconnected_output("not_connected", "Microsoft 365 não conectado para este usuário.")
}

fn token_error_output(error: ConnectorError) -> ToolExecutionOutput {
    match error {
        ConnectorError::ReconnectRequired | ConnectorError::NotConfigured => not_connected_output(),
        error => error_output(&error.to_string()),
    }
}

fn list_error_output(error: ConnectorError) -> ToolExecutionOutput {
    match error {
        ConnectorError::Unauthorized | ConnectorError::ReconnectRequired => not_connected_output(),
        error => error_output(&error.to_string()),
    }
}

fn file_entry(item: ExternalItem) -> Value {
    json!({
        "opaque_ref": format!("{}:{}", item.drive_id, item.item_id),
        "name": item.name,
        "path": item.path,
        "modified_at": item.modified_at,
        "is_folder": item.is_folder,
        "size_bytes": item.size_bytes,
    })
}

fn import_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "drive_id": { "type": "string", "description": "ID do drive/biblioteca de origem" },
            "item_id": { "type": "string", "description": "ID do arquivo na origem" },
            "title": { "type": "string", "description": "Título no Cofre (até 255 caracteres)" },
            "kind": { "type": "string", "enum": DOCUMENT_KINDS },
            "legal_case_id": { "type": "integer", "description": "ID opcional do processo no ERP" },
            "contact_id": { "type": "integer", "description": "ID opcional do contato no ERP" }
        },
        "required": ["drive_id", "item_id", "title"]
    })
}

async fn propose_import(ctx: &ToolContext<'_>, args: &Value) -> ToolResult {
    let case_id = ctx.case_id(args);
    let run = propose::proposing_run(ctx, case_id).await?.run;
    let drive_id = str_arg(args, "drive_id").ok_or_else(|| error_output("Informe drive_id do arquivo externo."))?;
    let item_id = str_arg(args, "item_id").ok_or_else(|| error_output("Informe item_id do arquivo externo."))?;
    let title = title_arg(args).ok_or_else(|| error_output("Informe um título válido (até 255 caracteres)."))?;
    let payload = ImportExternalFileProposalPayload {
        drive_id,
        item_id,
        title: title.clone(),
        kind: documents::document_kind_arg(args),
        legal_case_id: case_id,
        contact_id: int_arg(args, "contact_id"),
    };
    let prepared = PreparedProposal {
        case_id,
        contact_id: None,
        kind: PROPOSAL_KIND_IMPORT_EXTERNAL_FILE,
        summary: format!("Importar arquivo externo: {title}"),
        payload_json: payload_json(&payload),
        title,
        echo_case_id: false,
    };
    propose::record(ctx, &run, prepared).await
}
