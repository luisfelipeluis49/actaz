//! Storage side of process monitoring (#70, ADR 0073): enabling, the stale-tab-safe movement actions, read models and
//! the LGPD, rotation and member-removal hooks. Every mutation locks its row `FOR UPDATE` and checks the revision in
//! the same transaction.

use laravel::crypt::Encrypted;
use laravel::db::{self, FromRow, query};
use serde::Serialize;
use serde_json::json;

use super::{MOVEMENT_SUBJECT_TYPE, SUBJECT_TYPE, conflict, invalid, query_for};
use crate::models::process_monitor::{MOVEMENT_LIDA, MOVEMENT_NOVA, MOVEMENT_TRIADA};
use crate::models::{LegalCase, ProcessMonitor, record_activity};
use crate::support::cnj::CnjNumber;

pub const MAX_LIST: u64 = 500;
const NOT_MONITORABLE: &str = "Este processo não pode ser monitorado.";

/// Enables (or re-enables) monitoring of a case the caller may see. Atomic upsert on `(firm_id, legal_case_id)`: a
/// second call for an already active monitor is a 409, never a duplicate row.
pub async fn enable(firm_id: i64, actor_user_id: i64, legal_case: &LegalCase, provider: &str) -> laravel::Result<i64> {
    // Monitoring a sealed case would send its CNJ number to a third party (ADR 0073, amendment): disabled until the owner
    // and legal decide. The error is the same as for a non-judicial case, so it reveals nothing about the case.
    if !legal_case.is_judicial() || legal_case.is_sealed {
        return Err(invalid("legal_case_id", NOT_MONITORABLE));
    }
    // A sealed case keeps its number in `sealed_text`; the caller already proved visibility.
    let number = legal_case
        .text()
        .case_number
        .as_deref()
        .and_then(|raw| CnjNumber::parse(raw).ok())
        .ok_or_else(|| {
            invalid(
                "legal_case_id",
                "O processo precisa de um número CNJ válido para ser monitorado.",
            )
        })?;
    let provider_query = query_for(&number);
    let sealed_digits = laravel::crypt::encrypt_string(&provider_query.cnj_digits)?;
    let tribunal = provider_query.tribunal;
    let case_id = legal_case.id;

    let id = query!(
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
    .ok_or_else(|| conflict("Este processo já está sendo monitorado."))?;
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
        if row.revision != revision {
            return Err(conflict(
                "Este andamento foi alterado em outra aba. Recarregue a página e tente novamente.",
            ));
        }
        let allowed = match handling {
            Handling::Read => row.status == MOVEMENT_NOVA,
            Handling::Triage => row.status == MOVEMENT_NOVA || row.status == MOVEMENT_LIDA,
        };
        if !allowed {
            return Err(conflict("Este andamento já foi tratado."));
        }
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

// ---------------------------------------------------------------------------------------------------------------------
// Read models
// ---------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize)]
pub struct MonitorView {
    pub id: i64,
    pub legal_case_id: i64,
    pub tribunal: String,
    pub provider: String,
    pub active: bool,
    pub last_checked_at: Option<String>,
    pub last_error: Option<String>,
    pub consecutive_failures: i32,
    pub revision: i64,
    pub new_count: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct MovementView {
    pub id: i64,
    pub occurred_at: String,
    pub code: Option<String>,
    pub description: String,
    pub status: String,
    pub revision: i64,
}

#[derive(FromRow)]
struct MonitorRow {
    id: i64,
    legal_case_id: i64,
    tribunal: String,
    provider: String,
    active: bool,
    last_checked_at: Option<String>,
    last_error: Option<String>,
    consecutive_failures: i32,
    revision: i64,
    new_count: i64,
}

impl MonitorRow {
    fn into_view(self) -> MonitorView {
        MonitorView {
            id: self.id,
            legal_case_id: self.legal_case_id,
            tribunal: self.tribunal,
            provider: self.provider,
            active: self.active,
            last_checked_at: self.last_checked_at,
            last_error: self.last_error.map(|code| super::error_label(&code).to_string()),
            consecutive_failures: self.consecutive_failures,
            revision: self.revision,
            new_count: self.new_count,
        }
    }
}

/// Monitors of the given cases (comma-separated ids), with the count of new movements. One query for every reader.
async fn fetch_monitors(firm_id: i64, case_ids: String) -> laravel::Result<Vec<MonitorView>> {
    let rows = query!(
        "SELECT monitor.id, monitor.legal_case_id, monitor.tribunal, monitor.provider, monitor.active,
                to_char(monitor.last_checked_at AT TIME ZONE 'America/Sao_Paulo', 'DD/MM/YYYY HH24:MI') AS last_checked_at,
                monitor.last_error, monitor.consecutive_failures, monitor.revision,
                (SELECT count(*) FROM process_movements AS m
                    WHERE m.firm_id = monitor.firm_id AND m.monitor_id = monitor.id AND m.status = 'nova') AS new_count
            FROM process_monitors AS monitor
            WHERE monitor.firm_id = {firm_id}
                AND monitor.legal_case_id = ANY(string_to_array({case_ids}, ',')::bigint[])
            ORDER BY monitor.active DESC, monitor.id DESC"
    )
    .select_as::<MonitorRow>()
    .await?;
    Ok(rows.into_iter().map(MonitorRow::into_view).collect())
}

/// Monitors of the cases this user may see (case visibility is applied in SQL, so a hidden case's monitor is absent).
pub async fn monitors_visible_to(user_id: i64, firm_id: i64) -> laravel::Result<Vec<MonitorView>> {
    // Start from the monitored cases (ids only, ordered), then keep the ones this user may see. Filtering visible cases
    // first with a LIMIT would drop monitors of every case past the first page.
    let monitored: Vec<i64> = query!(
        "SELECT legal_case_id FROM process_monitors WHERE firm_id = {firm_id}
            ORDER BY active DESC, id DESC"
    )
    .select_as::<i64>()
    .await?;
    let mut visible: std::collections::HashSet<i64> = std::collections::HashSet::new();
    for chunk in monitored.chunks(1000) {
        let ids: Vec<i64> = chunk.to_vec();
        let found = LegalCase::query()
            .filter(LegalCase::visible_to(user_id, firm_id) & LegalCase::id.is_in(&ids))
            .order_by(LegalCase::id.asc())
            .get()
            .await?;
        visible.extend(found.into_iter().map(|case| case.id));
    }
    if visible.is_empty() {
        return Ok(Vec::new());
    }
    let mut ids: Vec<i64> = visible.into_iter().collect();
    ids.sort_unstable();
    let mut views = fetch_monitors(firm_id, ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")).await?;
    views.truncate(usize::try_from(MAX_LIST).unwrap_or(500));
    Ok(views)
}

#[derive(FromRow)]
struct MovementRow {
    id: i64,
    occurred_at: String,
    code: Option<String>,
    description_encrypted: Encrypted<String>,
    status: String,
    revision: i64,
}

/// The dossier section: the case's monitor and its latest movements. The caller has already proved the case is visible.
pub async fn case_section(
    firm_id: i64,
    legal_case_id: i64,
    limit: i64,
) -> laravel::Result<Option<(MonitorView, Vec<MovementView>)>> {
    let monitor = fetch_monitors(firm_id, legal_case_id.to_string())
        .await?
        .into_iter()
        .next();
    let Some(monitor) = monitor else {
        return Ok(None);
    };
    let monitor_id = monitor.id;
    let rows = query!(
        "SELECT id, to_char(occurred_at AT TIME ZONE 'America/Sao_Paulo', 'DD/MM/YYYY HH24:MI') AS occurred_at,
                code, description_encrypted, status, revision
            FROM process_movements
            WHERE firm_id = {firm_id} AND monitor_id = {monitor_id}
            ORDER BY occurred_at DESC, id DESC
            LIMIT {limit}"
    )
    .select_as::<MovementRow>()
    .await?;
    let movements = rows
        .into_iter()
        .map(|row| MovementView {
            id: row.id,
            occurred_at: row.occurred_at,
            code: row.code,
            description: row.description_encrypted.as_str().to_string(),
            status: row.status,
            revision: row.revision,
        })
        .collect();
    Ok(Some((monitor, movements)))
}

/// Visible judicial cases that carry a valid CNJ number and are not actively monitored: the "enable" choices.
pub async fn candidate_cases(user_id: i64, firm_id: i64) -> laravel::Result<Vec<(i64, String)>> {
    let cases = LegalCase::query()
        .filter(
            LegalCase::visible_to(user_id, firm_id)
                & LegalCase::case_type.eq(crate::models::legal_case::CASE_TYPE_JUDICIAL)
                & LegalCase::is_sealed.eq(false)
                & LegalCase::id.is_not_in(
                    ProcessMonitor::query()
                        .filter(ProcessMonitor::firm_id.eq(firm_id) & ProcessMonitor::active.eq(true))
                        .select_column(ProcessMonitor::legal_case_id),
                ),
        )
        .order_by(LegalCase::id.desc())
        .limit(MAX_LIST)
        .get()
        .await?;
    Ok(cases
        .into_iter()
        .filter_map(|case| {
            let text = case.text();
            let number = CnjNumber::parse(text.case_number.as_deref()?).ok()?;
            Some((case.id, format!("{} — {}", number, text.title)))
        })
        .collect())
}

/// The title of a case for the status page; callers only pass cases the user may see.
pub async fn case_titles(
    user_id: i64,
    firm_id: i64,
    ids: &[i64],
) -> laravel::Result<std::collections::HashMap<i64, String>> {
    if ids.is_empty() {
        return Ok(Default::default());
    }
    let cases = LegalCase::query()
        .filter(LegalCase::visible_to(user_id, firm_id) & LegalCase::id.is_in(ids.to_vec()))
        .get()
        .await?;
    Ok(cases
        .into_iter()
        .map(|case| {
            let text = case.text();
            let label = match text.case_number {
                Some(number) => format!("{number} — {}", text.title),
                None => text.title,
            };
            (case.id, label)
        })
        .collect())
}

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
