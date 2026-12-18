use laravel::db::{self, FromRow, Transaction};
use laravel::time::civil;
use serde::Serialize;
use serde_json::json;

use crate::models::{
    STATE_APROVADO, STATE_ARQUIVADO, STATE_ASSINADO, STATE_DESCARTADO, STATE_EM_ASSINATURA, STATE_EM_REVISAO,
    STATE_RASCUNHO, STATE_RETENCAO, STATE_SOLICITADO, record_activity,
};
use crate::services::crm_funnel::field_error;
use crate::services::retention::FINAL_STATUSES;
use crate::services::vault::DOCUMENT_KINDS;
use crate::support::civil_periods::add_years_cc132;

/// Default per-category retention policies: `(document_kind, default_years, legal_floor_years)`.
/// Legal floors & defaults to be validated by a lawyer before launch (ADR 0065).
pub const DEFAULT_RETENTION_POLICIES: [(&str, i32, i32); 6] = [
    ("petition", 5, 5),
    ("evidence", 5, 5),
    ("power_of_attorney", 5, 5),
    ("contract", 5, 5),
    ("receipt", 5, 5),
    ("other", 5, 1),
];

#[derive(Clone, Debug, Serialize)]
pub struct RetentionPolicyRow {
    pub document_kind: String,
    pub retention_years: i32,
    pub legal_floor_years: i32,
}

#[derive(Clone, Debug, Serialize)]
pub struct DueDocumentItem {
    pub id: i64,
    pub title: String,
    pub kind: String,
    pub lifecycle_state: String,
    pub sha256: String,
    pub retention_ends_on: civil::Date,
    pub legal_hold: bool,
    pub legal_case_id: Option<i64>,
    pub blocked_reason: Option<String>,
    pub pending_request_id: Option<i64>,
}

pub fn default_policy_for_kind(kind: &str) -> (i32, i32) {
    DEFAULT_RETENTION_POLICIES
        .iter()
        .find(|(k, _, _)| *k == kind)
        .map(|(_, def, floor)| (*def, *floor))
        .unwrap_or((5, 1))
}

pub fn allowed_next_states(from_state: &str, requires_review: bool) -> &'static [&'static str] {
    match from_state {
        STATE_SOLICITADO => {
            if requires_review {
                &[STATE_RASCUNHO, STATE_EM_REVISAO]
            } else {
                &[STATE_RASCUNHO, STATE_EM_REVISAO, STATE_ARQUIVADO]
            }
        }
        STATE_RASCUNHO => {
            if requires_review {
                &[STATE_EM_REVISAO]
            } else {
                &[STATE_EM_REVISAO, STATE_APROVADO, STATE_ARQUIVADO]
            }
        }
        STATE_EM_REVISAO => &[STATE_RASCUNHO, STATE_APROVADO],
        STATE_APROVADO => &[STATE_EM_ASSINATURA, STATE_ASSINADO, STATE_ARQUIVADO, STATE_RASCUNHO],
        STATE_EM_ASSINATURA => &[STATE_ASSINADO, STATE_APROVADO, STATE_RASCUNHO],
        STATE_ASSINADO => &[STATE_ARQUIVADO, STATE_RETENCAO],
        STATE_ARQUIVADO => &[STATE_RETENCAO, STATE_RASCUNHO, STATE_EM_ASSINATURA],
        STATE_RETENCAO => &[STATE_ARQUIVADO],
        // `descartado` is terminal; `descartado` can only be entered through disposal execution.
        STATE_DESCARTADO => &[],
        _ => &[],
    }
}

pub async fn firm_policies(firm_id: i64) -> laravel::Result<Vec<RetentionPolicyRow>> {
    #[derive(FromRow)]
    struct StoredPolicy {
        document_kind: String,
        retention_years: i32,
        legal_floor_years: i32,
    }
    let stored = db::query!(
        "SELECT document_kind, retention_years, legal_floor_years
         FROM vault_retention_policies
         WHERE firm_id = {firm_id}"
    )
    .select_as::<StoredPolicy>()
    .await?;

    let mut out = Vec::with_capacity(DOCUMENT_KINDS.len());
    for kind in DOCUMENT_KINDS {
        if let Some(row) = stored.iter().find(|r| r.document_kind == kind) {
            out.push(RetentionPolicyRow {
                document_kind: row.document_kind.clone(),
                retention_years: row.retention_years,
                legal_floor_years: row.legal_floor_years,
            });
        } else {
            let (def, floor) = default_policy_for_kind(kind);
            out.push(RetentionPolicyRow {
                document_kind: kind.to_string(),
                retention_years: def,
                legal_floor_years: floor,
            });
        }
    }
    Ok(out)
}

/// Checks the category and term, and returns the legal floor for the category.
fn validate_retention_policy(kind: &str, retention_years: i32) -> laravel::Result<i32> {
    if !DOCUMENT_KINDS.contains(&kind) {
        return Err(field_error("document_kind", "Categoria de documento inválida."));
    }
    let (_, floor) = default_policy_for_kind(kind);
    if retention_years < floor {
        return Err(field_error(
            "retention_years",
            &format!("O prazo mínimo legal para esta categoria é de {floor} ano(s)."),
        ));
    }
    if retention_years > 100 {
        return Err(field_error("retention_years", "Informe um prazo de até 100 anos."));
    }
    Ok(floor)
}

pub async fn upsert_retention_policy(
    firm_id: i64,
    actor_user_id: i64,
    kind: &str,
    retention_years: i32,
) -> laravel::Result<()> {
    let floor = validate_retention_policy(kind, retention_years)?;

    db::query!(
        "INSERT INTO vault_retention_policies (
            firm_id, document_kind, retention_years, legal_floor_years, updated_by_id
         )
         VALUES ({firm_id}, {kind}, {retention_years}, {floor}, {actor_user_id})
         ON CONFLICT (firm_id, document_kind)
         DO UPDATE SET
            retention_years = EXCLUDED.retention_years,
            updated_by_id = EXCLUDED.updated_by_id,
            updated_at = now()"
    )
    .insert()
    .await?;

    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "vault_retention_policy.updated",
        Some("VaultRetentionPolicy"),
        None,
        json!({ "document_kind": kind, "retention_years": retention_years }),
    )
    .await?;

    Ok(())
}

async fn retention_years_for_kind_in(tx: &mut Transaction<'_>, firm_id: i64, kind: &str) -> laravel::Result<i32> {
    let custom = tx
        .query("SELECT retention_years FROM vault_retention_policies WHERE firm_id = $1 AND document_kind = $2")
        .bind(firm_id)
        .bind(kind)
        .scalar::<i32>()
        .await?;
    Ok(custom.unwrap_or_else(|| default_policy_for_kind(kind).0))
}

pub(super) async fn compute_retention_ends_on_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    kind: &str,
    legal_case_id: Option<i64>,
    today: civil::Date,
) -> laravel::Result<Option<civil::Date>> {
    let policy_years = retention_years_for_kind_in(tx, firm_id, kind).await?;
    if let Some(case_id) = legal_case_id {
        #[derive(FromRow)]
        struct CaseDates {
            status: String,
            closed_on: Option<civil::Date>,
        }
        let case_row = tx
            .query("SELECT status, closed_on FROM legal_cases WHERE firm_id = $1 AND id = $2")
            .bind(firm_id)
            .bind(case_id)
            .select_one_as::<CaseDates>()
            .await?;
        let Some(case_row) = case_row else {
            return Ok(None);
        };
        if !FINAL_STATUSES.contains(&case_row.status.as_str()) {
            return Ok(None);
        }
        let Some(closed_on) = case_row.closed_on else {
            return Ok(None);
        };
        let years = i64::from(policy_years.max(5));
        return Ok(Some(add_years_cc132(closed_on, years)));
    }
    Ok(Some(add_years_cc132(today, i64::from(policy_years))))
}

/// Recomputes `retention_ends_on` for all non-erased Vault documents linked to `legal_case_id`.
/// Call inside the case update transaction when status or `closed_on` changes.
pub async fn recompute_case_documents_retention_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    legal_case_id: i64,
    case_status: &str,
    closed_on: Option<civil::Date>,
) -> laravel::Result<()> {
    let is_final = FINAL_STATUSES.contains(&case_status) && closed_on.is_some();
    if !is_final {
        return clear_case_retention(tx, firm_id, legal_case_id).await;
    }

    let closed = closed_on.expect("checked is_some");
    apply_case_retention(tx, firm_id, legal_case_id, closed).await
}

/// An open or reopened case clears the retention end date of its documents.
async fn clear_case_retention(tx: &mut Transaction<'_>, firm_id: i64, legal_case_id: i64) -> laravel::Result<()> {
    tx.query(
        "UPDATE vault_documents
         SET retention_ends_on = NULL, updated_at = now()
         WHERE firm_id = $1 AND legal_case_id = $2 AND erased_at IS NULL",
    )
    .bind(firm_id)
    .bind(legal_case_id)
    .update()
    .await?;
    Ok(())
}

/// A closed case sets each archived or retained document's end date from its kind's policy.
async fn apply_case_retention(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    legal_case_id: i64,
    closed: civil::Date,
) -> laravel::Result<()> {
    #[derive(FromRow)]
    struct CaseDoc {
        id: i64,
        kind: String,
    }
    let docs = tx
        .query(
            "SELECT id, kind FROM vault_documents
             WHERE firm_id = $1 AND legal_case_id = $2
               AND erased_at IS NULL AND lifecycle_state IN ('arquivado', 'retencao')
             FOR UPDATE",
        )
        .bind(firm_id)
        .bind(legal_case_id)
        .select_as::<CaseDoc>()
        .await?;
    for doc in docs {
        let policy_years = retention_years_for_kind_in(tx, firm_id, &doc.kind).await?;
        let ends_on = add_years_cc132(closed, i64::from(policy_years.max(5)));
        tx.query(
            "UPDATE vault_documents
             SET retention_ends_on = $1, archived_at = COALESCE(archived_at, now()), updated_at = now()
             WHERE firm_id = $2 AND id = $3",
        )
        .bind(ends_on)
        .bind(firm_id)
        .bind(doc.id)
        .update()
        .await?;
    }
    Ok(())
}
