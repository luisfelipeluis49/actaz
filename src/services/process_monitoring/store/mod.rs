//! Storage side of process monitoring (#70, ADR 0073): enabling, the stale-tab-safe movement actions, read models and
//! the LGPD, rotation and member-removal hooks. Every mutation locks its row `FOR UPDATE` and checks the revision in
//! the same transaction.

use laravel::crypt::Encrypted;
use laravel::db::{self, FromRow, query};
use serde::Serialize;
use serde_json::json;

use super::{MOVEMENT_SUBJECT_TYPE, SUBJECT_TYPE, conflict, invalid, query_for};
use crate::models::legal_case::CASE_TYPE_JUDICIAL;
use crate::models::process_monitor::{MOVEMENT_LIDA, MOVEMENT_NOVA, MOVEMENT_TRIADA};
use crate::models::{LegalCase, ProcessMonitor, record_activity};
use crate::support::cnj::CnjNumber;

pub const MAX_LIST: u64 = 500;
const NOT_MONITORABLE: &str = "Este processo não pode ser monitorado.";
const SEALED_OPT_IN_REQUIRED: &str =
    "Processos sigilosos exigem autorização expressa de um administrador antes de ativar o monitoramento.";

#[derive(FromRow)]
struct LockedCaseForEnable {
    case_type: String,
    is_sealed: bool,
    sealed_monitoring_opted_in: bool,
}

/// Enables (or re-enables) monitoring of a case the caller may see. Atomic upsert on `(firm_id, legal_case_id)` inside
/// a `FOR UPDATE` transaction on `legal_cases` to prevent a TOCTOU race with a concurrent sealed-opt-in revocation.
pub async fn enable(firm_id: i64, actor_user_id: i64, legal_case: &LegalCase, provider: &str) -> laravel::Result<i64> {
    ensure_monitorable(legal_case)?;
    // A sealed case keeps its number in `sealed_text`; the caller already proved visibility.
    let number = monitorable_number(legal_case)?;
    let provider_query = query_for(&number);
    let sealed_digits = laravel::crypt::encrypt_string(&provider_query.cnj_digits)?;
    let tribunal = provider_query.tribunal;
    let case_id = legal_case.id;

    db::transaction(async |_| {
        lock_and_verify_monitorable_case(firm_id, case_id).await?;
        let id = upsert_monitor(firm_id, case_id, &sealed_digits, &tribunal, provider, actor_user_id).await?;
        record_activity(
            Some(firm_id),
            Some(actor_user_id),
            "process_monitor.enabled",
            Some(SUBJECT_TYPE),
            Some(id),
            json!({ "provider": provider }),
        )
        .await?;
        Ok(id)
    })
    .await
}

async fn lock_and_verify_monitorable_case(firm_id: i64, case_id: i64) -> laravel::Result<()> {
    let row = query!(
        "SELECT case_type, is_sealed, sealed_monitoring_opted_in FROM legal_cases
            WHERE firm_id = {firm_id} AND id = {case_id} FOR UPDATE"
    )
    .select_as::<LockedCaseForEnable>()
    .await?
    .into_iter()
    .next()
    .ok_or_else(|| laravel::abort(404))?;
    if row.case_type != CASE_TYPE_JUDICIAL {
        return Err(invalid("legal_case_id", NOT_MONITORABLE));
    }
    if row.is_sealed && !row.sealed_monitoring_opted_in {
        return Err(invalid("legal_case_id", SEALED_OPT_IN_REQUIRED));
    }
    Ok(())
}

async fn upsert_monitor(
    firm_id: i64,
    case_id: i64,
    sealed_digits: &str,
    tribunal: &str,
    provider: &str,
    actor_user_id: i64,
) -> laravel::Result<i64> {
    query!(
        "INSERT INTO process_monitors (firm_id, legal_case_id, cnj_number_encrypted, tribunal, provider, created_by_user_id)
            VALUES ({firm_id}, {case_id}, {sealed_digits}, {tribunal}, {provider}, {actor_user_id})
            ON CONFLICT (firm_id, legal_case_id) DO UPDATE
                SET active = TRUE, cnj_number_encrypted = EXCLUDED.cnj_number_encrypted,
                    tribunal = EXCLUDED.tribunal, provider = EXCLUDED.provider, last_error = NULL,
                    consecutive_failures = 0, last_checked_at = NULL, revision = process_monitors.revision + 1,
                    updated_at = now()
                WHERE process_monitors.active = FALSE
            RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| conflict("Este processo já está sendo monitorado."))
}

fn ensure_monitorable(legal_case: &LegalCase) -> laravel::Result<()> {
    if !legal_case.is_judicial() {
        return Err(invalid("legal_case_id", NOT_MONITORABLE));
    }
    if legal_case.is_sealed && !legal_case.sealed_monitoring_opted_in {
        return Err(invalid("legal_case_id", SEALED_OPT_IN_REQUIRED));
    }
    Ok(())
}

/// The case's CNJ number, which the provider needs to be queried.
fn monitorable_number(legal_case: &LegalCase) -> laravel::Result<CnjNumber> {
    legal_case
        .text()
        .case_number
        .as_deref()
        .and_then(|raw| CnjNumber::parse(raw).ok())
        .ok_or_else(|| {
            invalid(
                "legal_case_id",
                "O processo precisa de um número CNJ válido para ser monitorado.",
            )
        })
}

#[derive(FromRow)]
struct LockedMonitor {
    legal_case_id: i64,
    active: bool,
    revision: i64,
}

/// The case a monitor follows, or 404 for a missing or foreign monitor. Callers then apply case visibility.
pub async fn monitor_case_id(firm_id: i64, monitor_id: i64) -> laravel::Result<i64> {
    query!("SELECT legal_case_id FROM process_monitors WHERE firm_id = {firm_id} AND id = {monitor_id}")
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

/// Turns a monitor off, under the row lock and after the revision check.
pub async fn deactivate(firm_id: i64, actor_user_id: i64, monitor_id: i64, revision: i64) -> laravel::Result<()> {
    db::transaction(async |_| {
        let row = query!(
            "SELECT legal_case_id, active, revision FROM process_monitors
                WHERE firm_id = {firm_id} AND id = {monitor_id} FOR UPDATE"
        )
        .select_as::<LockedMonitor>()
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| laravel::abort(404))?;
        if row.revision != revision {
            return Err(conflict(
                "Este monitoramento foi alterado em outra aba. Recarregue a página e tente novamente.",
            ));
        }
        if !row.active {
            return Err(conflict("Este monitoramento já está desativado."));
        }
        query!(
            "UPDATE process_monitors SET active = FALSE, revision = revision + 1, updated_at = now()
                WHERE firm_id = {firm_id} AND id = {monitor_id}"
        )
        .update()
        .await?;
        record_activity(
            Some(firm_id),
            Some(actor_user_id),
            "process_monitor.disabled",
            Some(SUBJECT_TYPE),
            Some(monitor_id),
            json!({ "legal_case_id": row.legal_case_id }),
        )
        .await?;
        Ok(())
    })
    .await
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handling {
    Read,
    Triage,
}

impl Handling {
    fn target(self) -> &'static str {
        match self {
            Handling::Read => MOVEMENT_LIDA,
            Handling::Triage => MOVEMENT_TRIADA,
        }
    }
}

#[derive(FromRow)]
struct LockedMovement {
    status: String,
    revision: i64,
}

/// Marks a movement of this case as read or triaged. The one-way machine is `nova → lida → triada` (a movement can be
/// triaged straight from `nova`); anything else, or a stale `revision`, is a 409. Triage records the human decision
/// only: it creates no deadline (AGENTS.md §5.5).
pub async fn handle_movement(
    firm_id: i64,
    legal_case_id: i64,
    actor_user_id: i64,
    movement_id: i64,
    revision: i64,
    handling: Handling,
) -> laravel::Result<()> {
    db::transaction(async |_| {
        let row = lock_movement(firm_id, legal_case_id, movement_id).await?;
        if row.revision != revision {
            return Err(conflict(
                "Este andamento foi alterado em outra aba. Recarregue a página e tente novamente.",
            ));
        }
        if !transition_allowed(&handling, &row.status) {
            return Err(conflict("Este andamento já foi tratado."));
        }
        let target = handling.target();
        set_handled(&handling, firm_id, movement_id, actor_user_id).await?;
        record_activity(
            Some(firm_id),
            Some(actor_user_id),
            &format!("process_movement.{target}"),
            Some(MOVEMENT_SUBJECT_TYPE),
            Some(movement_id),
            json!({ "legal_case_id": legal_case_id, "from_status": row.status }),
        )
        .await?;
        Ok(())
    })
    .await
}

/// Locks the movement's row (`FOR UPDATE`) and returns its status and revision. A movement of another case is a 404.
async fn lock_movement(firm_id: i64, legal_case_id: i64, movement_id: i64) -> laravel::Result<LockedMovement> {
    let row = query!(
        "SELECT movement.status, movement.revision
            FROM process_movements AS movement
            JOIN process_monitors AS monitor
                ON monitor.firm_id = movement.firm_id AND monitor.id = movement.monitor_id
            WHERE movement.firm_id = {firm_id} AND movement.id = {movement_id}
                AND monitor.legal_case_id = {legal_case_id}
            FOR UPDATE OF movement"
    )
    .select_as::<LockedMovement>()
    .await?
    .into_iter()
    .next()
    .ok_or_else(|| laravel::abort(404))?;
    Ok(row)
}

/// `nova → lida → triada`: a read needs `nova`; a triage also accepts `lida`.
fn transition_allowed(handling: &Handling, status: &str) -> bool {
    match handling {
        Handling::Read => status == MOVEMENT_NOVA,
        Handling::Triage => status == MOVEMENT_NOVA || status == MOVEMENT_LIDA,
    }
}

/// Writes the handling and bumps the movement's revision.
async fn set_handled(handling: &Handling, firm_id: i64, movement_id: i64, actor_user_id: i64) -> laravel::Result<()> {
    let target = handling.target();
    match handling {
        Handling::Read => {
            query!(
                "UPDATE process_movements
                    SET status = {target}, read_by_user_id = {actor_user_id}, handled_at = now(),
                        revision = revision + 1
                    WHERE firm_id = {firm_id} AND id = {movement_id}"
            )
            .update()
            .await?;
        }
        Handling::Triage => {
            query!(
                "UPDATE process_movements
                    SET status = {target}, triaged_by_user_id = {actor_user_id}, handled_at = now(),
                        revision = revision + 1
                    WHERE firm_id = {firm_id} AND id = {movement_id}"
            )
            .update()
            .await?;
        }
    }
    Ok(())
}

mod sealed_opt_in;
mod views;
pub use sealed_opt_in::*;
pub use views::*;

// ---------------------------------------------------------------------------------------------------------------------
// LGPD, rotation and member-removal hooks
// ---------------------------------------------------------------------------------------------------------------------

/// Member removal (ADR 0073): the user references on monitors and movements are cut. Runs inside `with_erasure`.
pub async fn pseudonymize_member_in(firm_id: i64, user_id: i64) -> laravel::Result<()> {
    query!(
        "UPDATE process_monitors SET created_by_user_id = NULL, updated_at = now()
            WHERE firm_id = {firm_id} AND created_by_user_id = {user_id}"
    )
    .update()
    .await?;
    query!(
        "UPDATE process_movements SET read_by_user_id = NULL
            WHERE firm_id = {firm_id} AND read_by_user_id = {user_id}"
    )
    .update()
    .await?;
    query!(
        "UPDATE process_movements SET triaged_by_user_id = NULL
            WHERE firm_id = {firm_id} AND triaged_by_user_id = {user_id}"
    )
    .update()
    .await?;
    Ok(())
}

#[derive(Clone, Debug, Serialize)]
pub struct ExportedMovement {
    pub occurred_at: String,
    pub code: Option<String>,
    pub description: String,
    pub status: String,
}

#[derive(FromRow)]
struct ExportRow {
    occurred_at: String,
    code: Option<String>,
    description_encrypted: Encrypted<String>,
    status: String,
}

/// LGPD export (ADR 0064): the movements of this contact's NON-sealed, normal-confidentiality cases, newest first.
/// Sealed and confidential cases are never exported, exactly as their case rows are not.
pub async fn export_for_contact(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<ExportedMovement>> {
    let rows = query!(
        "SELECT to_char(movement.occurred_at AT TIME ZONE 'America/Sao_Paulo', 'DD/MM/YYYY HH24:MI') AS occurred_at,
                movement.code, movement.description_encrypted, movement.status
            FROM process_movements AS movement
            JOIN process_monitors AS monitor ON monitor.firm_id = movement.firm_id AND monitor.id = movement.monitor_id
            JOIN legal_cases AS lc ON lc.firm_id = monitor.firm_id AND lc.id = monitor.legal_case_id
            WHERE movement.firm_id = {firm_id} AND lc.contact_id = {contact_id}
                AND lc.is_sealed = FALSE AND lc.confidentiality_level = 'normal'
            ORDER BY movement.occurred_at DESC, movement.id DESC
            LIMIT 1000"
    )
    .select_as::<ExportRow>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| ExportedMovement {
            occurred_at: row.occurred_at,
            code: row.code,
            description: row.description_encrypted.as_str().to_string(),
            status: row.status,
        })
        .collect())
}

/// `sealed:rotate-keys`: re-wraps CNJ numbers and movement text sealed under the previous `APP_KEY` (ADR 0073). One
/// transaction, under row locks. `raw_sha256` is keyed too but nothing looks it up, so it needs no re-computation.
pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        let mut changed = 0_u64;
        let monitors = tx
            .query("SELECT firm_id, id, cnj_number_encrypted FROM process_monitors ORDER BY firm_id, id FOR UPDATE")
            .select_as::<(i64, i64, Encrypted<String>)>()
            .await?;
        for (firm_id, id, cnj) in monitors {
            if cnj.uses_previous_key() {
                let rewrapped = laravel::crypt::encrypt_string(cnj.as_str())?;
                tx.query("UPDATE process_monitors SET cnj_number_encrypted = $3 WHERE firm_id = $1 AND id = $2")
                    .bind(firm_id)
                    .bind(id)
                    .bind(rewrapped)
                    .update()
                    .await?;
                changed += 1;
            }
        }
        let movements = tx
            .query("SELECT firm_id, id, description_encrypted FROM process_movements ORDER BY firm_id, id FOR UPDATE")
            .select_as::<(i64, i64, Encrypted<String>)>()
            .await?;
        for (firm_id, id, description) in movements {
            if description.uses_previous_key() {
                let rewrapped = laravel::crypt::encrypt_string(description.as_str())?;
                tx.query("UPDATE process_movements SET description_encrypted = $3 WHERE firm_id = $1 AND id = $2")
                    .bind(firm_id)
                    .bind(id)
                    .bind(rewrapped)
                    .update()
                    .await?;
                changed += 1;
            }
        }
        Ok::<_, laravel::Error>(changed)
    })
    .await
}
