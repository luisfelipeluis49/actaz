//! Draft generation from published templates (ADR 0066).
//!
//! The text is deterministic and never goes to a model. The PDF renderer (ADR 0088) draws it before the transaction
//! opens, and the file enters the Vault as a `rascunho` document, with confidentiality inherited from the case. The generation row, the Vault document, and its initial
//! version commit in one transaction, and `request_id` makes a retry return the same document.

use std::collections::BTreeMap;

use laravel::crypt::{self, Encrypted};
use laravel::db;
use serde::Serialize;

use crate::models::confidentiality::level_rank;
use crate::models::sealed_case_view::SURFACE_VAULT;
use crate::models::{
    DocumentClauseVersion, DocumentGeneration, DocumentTemplate, DocumentTemplatePolicy, DocumentTemplateVersion,
    FirmSecurityPolicy, LEVEL_CONFIDENCIAL, LEVEL_NORMAL, LEVEL_SIGILOSO, SealedCaseView, User, VaultDocument,
};
use crate::services::crm_funnel::field_error;
use crate::services::document_templates::draft_pdf;
use crate::services::document_templates::fields::{self, FIELDS, Resolved};
use crate::services::document_templates::grammar::{self, Context, Node, Values};
use crate::services::document_templates::versioning::{PinnedRef, find_template};
use crate::services::pdf::{self, PdfRenderer};
use crate::services::vault::{self, NewDocument};

/// Client-supplied idempotency key for one generation attempt.
pub fn valid_request_id(value: &str) -> bool {
    let len = value.len();
    (8..=64).contains(&len) && value.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// One merge field as shown on the review page.
#[derive(Debug, Clone, Serialize)]
pub struct PreviewField {
    pub name: String,
    pub label: String,
    pub value: Option<String>,
    /// `preenchido` (resolved from firm data), `ausente` (must be typed), or `opcional` (only inside a conditional block).
    pub status: &'static str,
}

pub struct Preview {
    pub template: DocumentTemplate,
    pub version: DocumentTemplateVersion,
    pub fields: Vec<PreviewField>,
    pub missing: Vec<String>,
    pub case_visible: bool,
}

struct Loaded {
    template: DocumentTemplate,
    version: DocumentTemplateVersion,
    nodes: Vec<Node>,
    clauses: BTreeMap<i64, Vec<Node>>,
    clause_version_ids: Vec<i64>,
    used_fields: std::collections::BTreeSet<String>,
    resolved: Resolved,
}

async fn load(
    user: &User,
    firm_id: i64,
    template_id: i64,
    legal_case_id: Option<i64>,
    contact_id: Option<i64>,
) -> laravel::Result<Loaded> {
    let template = find_template(firm_id, template_id).await?;
    let Some(version_id) = template.published_version_id else {
        return Err(field_error("template_id", "Este modelo não tem versão publicada."));
    };
    let can_manage = DocumentTemplatePolicy::manage(user, &firm_id).await;
    if template.restricted && !can_manage {
        return Err(laravel::abort(403));
    }
    let version = DocumentTemplateVersion::query()
        .filter(DocumentTemplateVersion::firm_id.eq(firm_id) & DocumentTemplateVersion::id.eq(version_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(500))?;
    let parsed = grammar::parse(&version.source, Context::Template).map_err(|e| field_error("source", &e.0))?;
    let pins: Vec<PinnedRef> = serde_json::from_str(&version.clause_refs).map_err(|_| laravel::abort(500))?;

    let (clauses, clause_version_ids, used_fields) = load_clauses(firm_id, &pins, parsed.fields.clone()).await?;

    let resolved = fields::resolve(user, firm_id, legal_case_id, contact_id, can_manage).await?;
    Ok(Loaded {
        template,
        version,
        nodes: parsed.nodes,
        clauses,
        clause_version_ids,
        used_fields,
        resolved,
    })
}

/// Parsed bodies of the pinned clause versions, their version ids, and the merge fields they add.
async fn load_clauses(
    firm_id: i64,
    pins: &[PinnedRef],
    mut used_fields: std::collections::BTreeSet<String>,
) -> laravel::Result<(BTreeMap<i64, Vec<Node>>, Vec<i64>, std::collections::BTreeSet<String>)> {
    let mut clauses = BTreeMap::new();
    let mut clause_version_ids = Vec::new();
    for pin in pins {
        let body = DocumentClauseVersion::query()
            .filter(DocumentClauseVersion::firm_id.eq(firm_id) & DocumentClauseVersion::id.eq(pin.clause_version_id))
            .first()
            .await?
            .ok_or_else(|| laravel::abort(500))?;
        let clause = grammar::parse(&body.body, Context::Clause).map_err(|e| field_error("source", &e.0))?;
        used_fields.extend(clause.fields);
        clauses.insert(pin.clause_id, clause.nodes);
        clause_version_ids.push(pin.clause_version_id);
    }
    Ok((clauses, clause_version_ids, used_fields))
}

/// The review page: every merge field the template uses, with its resolved value or its gap.
pub async fn preview(
    user: &User,
    firm_id: i64,
    template_id: i64,
    legal_case_id: Option<i64>,
    contact_id: Option<i64>,
) -> laravel::Result<Preview> {
    let loaded = load(user, firm_id, template_id, legal_case_id, contact_id).await?;
    let missing = fields_to_type(&loaded);
    let fields = FIELDS
        .iter()
        .filter(|(name, _, _)| loaded.used_fields.contains(*name))
        .map(|(name, label, _)| {
            let value = loaded.resolved.values.get(*name).cloned();
            let status = if value.is_some() {
                "preenchido"
            } else if missing.contains(*name) {
                "ausente"
            } else {
                "opcional"
            };
            PreviewField {
                name: name.to_string(),
                label: label.to_string(),
                value,
                status,
            }
        })
        .collect();
    Ok(Preview {
        template: loaded.template,
        version: loaded.version,
        fields,
        missing: missing.into_iter().collect(),
        case_visible: loaded.resolved.case.is_some(),
    })
}

/// Every field the user has to type. Typing one can show a conditional block, whose own gaps are then needed too.
fn fields_to_type(loaded: &Loaded) -> std::collections::BTreeSet<String> {
    let mut values = loaded.resolved.values.clone();
    let mut needed = std::collections::BTreeSet::new();
    loop {
        let missing = missing_fields(loaded, &values);
        if missing.is_empty() {
            return needed;
        }
        values.extend(missing.iter().map(|field| (field.clone(), "typed".to_string())));
        needed.extend(missing);
    }
}

/// The fields the document needs and `values` does not have.
fn missing_fields(loaded: &Loaded, values: &Values) -> std::collections::BTreeSet<String> {
    let mut missing = grammar::missing_fields(&loaded.nodes, values);
    for nodes in loaded.clauses.values() {
        missing.extend(grammar::missing_fields(nodes, values));
    }
    missing
}

pub struct GenerateInput<'a> {
    pub request_id: &'a str,
    pub legal_case_id: Option<i64>,
    pub contact_id: Option<i64>,
    /// Values typed by the user. Accepted only for fields the template uses and that no source resolved.
    pub manual_values: BTreeMap<String, String>,
}

const IN_PROGRESS_MESSAGE: &str = "A geração ainda está em andamento. Tente novamente.";

/// The merge values for a draft: resolved values plus typed ones, accepted only for fields no source resolved.
fn merge_manual_values(loaded: &Loaded, manual_values: &BTreeMap<String, String>) -> laravel::Result<Values> {
    let mut values: Values = loaded.resolved.values.clone();
    for (field, raw) in manual_values {
        if !fields::is_known(field) || !loaded.used_fields.contains(field) {
            return Err(field_error("valores", "Campo não utilizado neste modelo."));
        }
        if loaded.resolved.values.contains_key(field) {
            return Err(field_error(
                "valores",
                "Campo já preenchido a partir dos dados do escritório.",
            ));
        }
        let cleaned = grammar::sanitize_value(raw).map_err(|e| field_error("valores", &e.0))?;
        if !cleaned.is_empty() {
            values.insert(field.clone(), cleaned);
        }
    }
    Ok(values)
}

/// Everything persisted for one generation, computed before the transaction opens.
struct Draft {
    firm_id: i64,
    actor_id: i64,
    request_id: String,
    template_id: i64,
    template_version_id: i64,
    clause_ids_json: String,
    values_encrypted: String,
    case_id: Option<i64>,
    contact_id: Option<i64>,
    title: String,
    kind: String,
    level: &'static str,
}

impl Draft {
    async fn build(
        user: &User,
        firm_id: i64,
        loaded: &Loaded,
        values: &Values,
        title: String,
        request_id: &str,
    ) -> laravel::Result<Self> {
        let firm_default = FirmSecurityPolicy::default_vault_level(firm_id).await?;
        let case_level = loaded
            .resolved
            .case
            .as_ref()
            .map(|c| c.effective_confidentiality_level());
        let values_json = serde_json::to_string(values).map_err(|_| laravel::abort(500))?;
        Ok(Self {
            firm_id,
            actor_id: user.id,
            request_id: request_id.to_string(),
            template_id: loaded.template.id,
            template_version_id: loaded.version.id,
            clause_ids_json: serde_json::to_string(&loaded.clause_version_ids).map_err(|_| laravel::abort(500))?,
            values_encrypted: crypt::encrypt_string(&values_json)?,
            case_id: loaded.resolved.case.as_ref().map(|c| c.id),
            contact_id: loaded.resolved.contact.as_ref().map(|c| c.id),
            title,
            kind: loaded.template.document_type.clone(),
            level: inherited_level(case_level, &firm_default),
        })
    }
}

/// Generates the draft, or returns the document from an earlier identical request.
pub async fn generate(
    renderer: &dyn PdfRenderer,
    user: &User,
    firm_id: i64,
    template_id: i64,
    input: GenerateInput<'_>,
) -> laravel::Result<VaultDocument> {
    if !valid_request_id(input.request_id) {
        return Err(field_error("request_id", "Identificador de geração inválido."));
    }
    if let Some(existing) = replay(user, firm_id, input.request_id).await? {
        return Ok(existing);
    }

    let loaded = load(user, firm_id, template_id, input.legal_case_id, input.contact_id).await?;
    let values = merge_manual_values(&loaded, &input.manual_values)?;
    ensure_no_missing_fields(&loaded, &values)?;

    let text = grammar::render(&loaded.nodes, &values, &loaded.clauses).map_err(|e| field_error("source", &e.0))?;
    let title = document_title(&loaded.template.name);
    let bytes = pdf::render(renderer, draft_pdf::document(&title, &text)).await?;
    let draft = Draft::build(user, firm_id, &loaded, &values, title, input.request_id).await?;
    let document_id = vault::reserve_document_id().await?;
    let prepared = vault::prepare_document(firm_id, document_id, &draft.title, bytes).await?;

    let vault_id = match insert_draft(&draft, &prepared).await {
        Ok(Some(vault_id)) => vault_id,
        outcome => return abandon_upload(user, &draft, &prepared, outcome).await,
    };
    record_generation(user, &loaded, &draft, vault_id).await?;

    VaultDocument::query()
        .filter(VaultDocument::firm_id.eq(firm_id) & VaultDocument::id.eq(vault_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(500))
}

/// The claim failed: drop the uploaded object. When another request with the same key won the race, return the
/// winner's document.
async fn abandon_upload(
    user: &User,
    draft: &Draft,
    prepared: &vault::PreparedDocument,
    outcome: laravel::Result<Option<i64>>,
) -> laravel::Result<VaultDocument> {
    let _ = vault::discard_object(&prepared.storage_path).await;
    outcome?;
    match replay(user, draft.firm_id, &draft.request_id).await? {
        Some(existing) => Ok(existing),
        None => Err(laravel::abort_with(409, IN_PROGRESS_MESSAGE)),
    }
}

async fn record_generation(user: &User, loaded: &Loaded, draft: &Draft, vault_id: i64) -> laravel::Result<()> {
    if let Some(case) = &loaded.resolved.case {
        SealedCaseView::record(user.id, case, SURFACE_VAULT).await?;
    }
    let _ = crate::models::record_activity(
        Some(draft.firm_id),
        Some(user.id),
        "modelos.documento_gerado",
        Some("document_template"),
        Some(draft.template_id),
        serde_json::json!({ "vault_document_id": vault_id, "template_version_id": draft.template_version_id }),
    )
    .await;
    Ok(())
}

fn ensure_no_missing_fields(loaded: &Loaded, values: &Values) -> laravel::Result<()> {
    let missing = missing_fields(loaded, values);
    if missing.is_empty() {
        return Ok(());
    }
    let labels: Vec<&str> = FIELDS
        .iter()
        .filter(|(name, _, _)| missing.contains(*name))
        .map(|(_, label, _)| *label)
        .collect();
    Err(field_error(
        "valores",
        &format!("Preencha os campos antes de gerar: {}.", labels.join(", ")),
    ))
}

/// Claims the request key and writes the draft in one transaction; `None` when another request already claimed it.
async fn insert_draft(draft: &Draft, prepared: &vault::PreparedDocument) -> laravel::Result<Option<i64>> {
    db::transaction(async |tx| {
        let Some(generation_id) = claim_generation(tx, draft).await? else {
            return Ok(None);
        };
        let document = NewDocument {
            title: &draft.title,
            kind: &draft.kind,
            legal_case_id: draft.case_id,
            contact_id: draft.contact_id,
            uploaded_by_id: Some(draft.actor_id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        };
        let vault_id = vault::insert_prepared(tx, prepared, &document, None).await?;
        mark_as_draft(tx, draft, vault_id).await?;
        tx.query("UPDATE document_generations SET vault_document_id = $1 WHERE id = $2")
            .bind(vault_id)
            .bind(generation_id)
            .update()
            .await?;
        Ok(Some(vault_id))
    })
    .await
}

async fn claim_generation(tx: &mut db::Transaction<'_>, draft: &Draft) -> laravel::Result<Option<i64>> {
    tx.query(
        "INSERT INTO document_generations
            (firm_id, request_id, template_id, template_version_id, clause_version_ids,
             legal_case_id, contact_id, values_encrypted, created_by_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
         ON CONFLICT (firm_id, request_id) DO NOTHING RETURNING id",
    )
    .bind(draft.firm_id)
    .bind(&draft.request_id)
    .bind(draft.template_id)
    .bind(draft.template_version_id)
    .bind(&draft.clause_ids_json)
    .bind(draft.case_id)
    .bind(draft.contact_id)
    .bind(&draft.values_encrypted)
    .bind(draft.actor_id)
    .scalar::<i64>()
    .await
}

async fn mark_as_draft(tx: &mut db::Transaction<'_>, draft: &Draft, vault_id: i64) -> laravel::Result<()> {
    tx.query(
        "UPDATE vault_documents
         SET lifecycle_state = 'rascunho', draft_author_id = $1, confidentiality_level = $2
         WHERE firm_id = $3 AND id = $4",
    )
    .bind(draft.actor_id)
    .bind(draft.level)
    .bind(draft.firm_id)
    .bind(vault_id)
    .update()
    .await?;
    Ok(())
}

/// The document from an earlier request with the same key. Only the requester may replay it.
async fn replay(user: &User, firm_id: i64, request_id: &str) -> laravel::Result<Option<VaultDocument>> {
    let Some(generation) = DocumentGeneration::query()
        .filter(DocumentGeneration::firm_id.eq(firm_id) & DocumentGeneration::request_id.eq(request_id.to_string()))
        .first()
        .await?
    else {
        return Ok(None);
    };
    if generation.created_by_id != user.id {
        return Err(laravel::abort(404));
    }
    let Some(vault_id) = generation.vault_document_id else {
        return Err(laravel::abort_with(409, IN_PROGRESS_MESSAGE));
    };
    let document = VaultDocument::query()
        .filter(VaultDocument::firm_id.eq(firm_id) & VaultDocument::id.eq(vault_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if !document.is_visible_to(user).await? {
        return Err(laravel::abort(404));
    }
    Ok(Some(document))
}

/// The Vault level of a draft: the stricter of the case level and the firm default.
pub fn inherited_level(case_level: Option<&str>, firm_default: &str) -> &'static str {
    let rank = case_level.map_or(0, level_rank).max(level_rank(firm_default));
    match rank {
        0 => LEVEL_NORMAL,
        1 => LEVEL_CONFIDENCIAL,
        _ => LEVEL_SIGILOSO,
    }
}

fn document_title(template_name: &str) -> String {
    let title = format!("Minuta: {}", template_name.trim());
    title.chars().take(200).collect()
}

#[derive(db::FromRow)]
struct GenerationValuesRow {
    id: i64,
    firm_id: i64,
    values_encrypted: Option<Encrypted<String>>,
}

/// Re-wraps generation field values that still use a previous APP_KEY (`sealed:rotate-keys`, ADR 0066).
pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        let mut after_id = 0i64;
        let mut rotated = 0u64;
        loop {
            let rows = tx
                .query(
                    "SELECT id, firm_id, values_encrypted FROM document_generations
                     WHERE id > $1 AND values_encrypted IS NOT NULL ORDER BY id LIMIT 100",
                )
                .bind(after_id)
                .select_as::<GenerationValuesRow>()
                .await?;
            let Some(last) = rows.last() else {
                return Ok(rotated);
            };
            after_id = last.id;
            for row in rows {
                rotated += u64::from(rewrap_generation_values(tx, row).await?);
            }
        }
    })
    .await
}

async fn rewrap_generation_values(tx: &mut db::Transaction<'_>, row: GenerationValuesRow) -> laravel::Result<bool> {
    let Some(value) = row.values_encrypted.filter(Encrypted::uses_previous_key) else {
        return Ok(false);
    };
    let rewrapped = crypt::encrypt_string(value.as_str())?;
    // Key maintenance scans every tenant. The update matches both the tenant and the row from the scan.
    tx.query("UPDATE document_generations SET values_encrypted = $1 WHERE firm_id = $2 AND id = $3")
        .bind(rewrapped)
        .bind(row.firm_id)
        .bind(row.id)
        .update()
        .await?;
    Ok(true)
}
