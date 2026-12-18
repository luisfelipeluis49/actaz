use laravel::db::{self, query};
use laravel::time::civil::Date;
use serde_json::json;

use super::views::NewObligation;
use super::{SUBJECT_TYPE, invalid};
use crate::models::document_obligation::{
    KINDS, RECURRENCE_CUSTOM_DAYS, RECURRENCE_MONTHLY, RECURRENCE_NONE, RECURRENCE_YEARLY, STATUS_ABERTA,
};
use crate::models::{LegalCase, record_activity};

// ---------------------------------------------------------------------------------------------------------------------
// Writes
// ---------------------------------------------------------------------------------------------------------------------

#[derive(laravel::db::FromRow)]
pub(super) struct LockedRow {
    pub(super) status: String,
    pub(super) revision: i64,
    pub(super) series_start_on: Date,
    pub(super) occurrence_index: i32,
    pub(super) recurrence_kind: String,
    pub(super) recurrence_interval_days: Option<i32>,
    pub(super) recurrence_ends_on: Option<Date>,
    pub(super) snooze_count: i32,
}

/// Locks the row of this firm and returns it, or 404 for a missing or foreign row.
pub(super) async fn lock(firm_id: i64, id: i64) -> laravel::Result<LockedRow> {
    query!(
        "SELECT status, revision, series_start_on, occurrence_index, recurrence_kind,
                recurrence_interval_days, recurrence_ends_on, snooze_count
            FROM document_obligations
            WHERE firm_id = {firm_id} AND id = {id}
            FOR UPDATE"
    )
    .select_as::<LockedRow>()
    .await?
    .into_iter()
    .next()
    .ok_or_else(|| laravel::abort(404))
}

pub(super) fn check_revision(row: &LockedRow, expected: i64) -> laravel::Result<()> {
    if row.revision != expected {
        return Err(laravel::abort_with(
            409,
            "Este vencimento foi alterado em outra aba. Recarregue a página e tente novamente.",
        ));
    }
    Ok(())
}

pub(super) fn check_open(row: &LockedRow) -> laravel::Result<()> {
    if row.status != STATUS_ABERTA {
        return Err(laravel::abort_with(409, "Este vencimento já foi encerrado."));
    }
    Ok(())
}

pub(super) async fn log_event(
    firm_id: i64,
    obligation_id: i64,
    action: &str,
    from: Option<&str>,
    to: Option<&str>,
    actor_user_id: i64,
    reason: Option<&str>,
) -> laravel::Result<()> {
    let reason_encrypted = reason.map(laravel::crypt::encrypt_string).transpose()?;
    query!(
        "INSERT INTO document_obligation_events
            (firm_id, obligation_id, action, from_status, to_status, actor_user_id, reason_encrypted)
            VALUES ({firm_id}, {obligation_id}, {action}, {from}, {to}, {actor_user_id}, {reason_encrypted})"
    )
    .statement()
    .await?;
    Ok(())
}

/// Column values of a new obligation, with the title and notes already sealed.
struct NewRow<'a> {
    kind: &'a str,
    legal_case_id: Option<i64>,
    contact_id: Option<i64>,
    vault_document_id: Option<i64>,
    responsible_user_id: Option<i64>,
    due_on: Date,
    recurrence_kind: &'a str,
    interval: Option<i32>,
    ends_on: Option<Date>,
    lead_days: String,
    title_encrypted: String,
    notes_encrypted: Option<String>,
}

/// Validates the input against the firm and inserts the obligation with its first `created` event.
pub async fn create(firm_id: i64, actor_user_id: i64, input: NewObligation<'_>) -> laravel::Result<i64> {
    let title = validate_new_obligation(firm_id, &input).await?;
    let row = seal_new_obligation(&input, title)?;
    db::transaction(async |_| insert_created_obligation(firm_id, actor_user_id, row).await).await
}

/// Checks the kind, title, notes, recurrence and firm links; returns the trimmed title.
async fn validate_new_obligation<'a>(firm_id: i64, input: &NewObligation<'a>) -> laravel::Result<&'a str> {
    if !KINDS.contains(&input.kind) {
        return Err(invalid("kind", "Selecione um tipo de vencimento válido."));
    }
    let title = input.title.trim();
    if title.is_empty() || title.chars().count() > 255 {
        return Err(invalid("title", "Informe um título de até 255 caracteres."));
    }
    if input.notes.is_some_and(|notes| notes.chars().count() > 2000) {
        return Err(invalid("notes", "As observações devem ter até 2000 caracteres."));
    }
    validate_recurrence(input)?;
    check_firm_links(firm_id, input).await?;
    Ok(title)
}

/// Encrypts the title and notes (title first) and collects the other columns.
fn seal_new_obligation<'a>(input: &NewObligation<'a>, title: &str) -> laravel::Result<NewRow<'a>> {
    let title_encrypted = laravel::crypt::encrypt_string(title)?;
    let notes_encrypted = input
        .notes
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(laravel::crypt::encrypt_string)
        .transpose()?;
    Ok(NewRow {
        kind: input.kind,
        legal_case_id: input.legal_case_id,
        contact_id: input.contact_id,
        vault_document_id: input.vault_document_id,
        responsible_user_id: input.responsible_user_id,
        due_on: input.due_on,
        recurrence_kind: input.recurrence_kind,
        interval: input.recurrence_interval_days,
        ends_on: input.recurrence_ends_on,
        lead_days: input.lead_days.iter().map(i64::to_string).collect::<Vec<_>>().join(","),
        title_encrypted,
        notes_encrypted,
    })
}

async fn insert_created_obligation(firm_id: i64, actor_user_id: i64, row: NewRow<'_>) -> laravel::Result<i64> {
    let (kind, legal_case_id, vault_document_id) = (row.kind, row.legal_case_id, row.vault_document_id);
    let id = insert_obligation_row(firm_id, actor_user_id, row).await?;
    log_event(firm_id, id, "created", None, Some(STATUS_ABERTA), actor_user_id, None).await?;
    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "document_obligation.created",
        Some(SUBJECT_TYPE),
        Some(id),
        json!({ "kind": kind, "legal_case_id": legal_case_id, "vault_document_id": vault_document_id }),
    )
    .await?;
    Ok(id)
}

async fn insert_obligation_row(firm_id: i64, actor_user_id: i64, row: NewRow<'_>) -> laravel::Result<i64> {
    let NewRow {
        kind,
        legal_case_id,
        contact_id,
        vault_document_id,
        responsible_user_id,
        due_on,
        recurrence_kind,
        interval,
        ends_on,
        lead_days,
        title_encrypted,
        notes_encrypted,
    } = row;
    query!(
        "INSERT INTO document_obligations
            (firm_id, kind, title_encrypted, notes_encrypted, legal_case_id, contact_id, vault_document_id,
             due_on, series_start_on, occurrence_index, recurrence_kind, recurrence_interval_days,
             recurrence_ends_on, lead_days, responsible_user_id, status, created_by_user_id, updated_by_user_id)
            VALUES ({firm_id}, {kind}, {title_encrypted}, {notes_encrypted}, {legal_case_id},
             {contact_id}, {vault_document_id}, {due_on}, {due_on}, 0, {recurrence_kind},
             {interval}, {ends_on}, {lead_days}, {responsible_user_id}, {STATUS_ABERTA},
             {actor_user_id}, {actor_user_id})
            RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(500))
}

fn validate_recurrence(input: &NewObligation<'_>) -> laravel::Result<()> {
    match input.recurrence_kind {
        RECURRENCE_NONE | RECURRENCE_MONTHLY | RECURRENCE_YEARLY => {
            if input.recurrence_interval_days.is_some() {
                return Err(invalid(
                    "recurrence_interval_days",
                    "Este tipo de recorrência não usa intervalo em dias.",
                ));
            }
        }
        RECURRENCE_CUSTOM_DAYS => match input.recurrence_interval_days {
            Some(days) if (1..=3660).contains(&days) => {}
            _ => {
                return Err(invalid(
                    "recurrence_interval_days",
                    "Informe um intervalo de 1 a 3660 dias.",
                ));
            }
        },
        _ => return Err(invalid("recurrence_kind", "Selecione uma recorrência válida.")),
    }
    if let Some(end) = input.recurrence_ends_on {
        if input.recurrence_kind == RECURRENCE_NONE {
            return Err(invalid(
                "recurrence_ends_on",
                "Informe a recorrência antes da data final.",
            ));
        }
        if end < input.due_on {
            return Err(invalid(
                "recurrence_ends_on",
                "A data final deve ser igual ou posterior ao vencimento.",
            ));
        }
    }
    Ok(())
}

/// Links and responsibility must belong to the firm. The handler already checked the user may see the case and the
/// document (a hidden one gets 404 there).
async fn check_firm_links(firm_id: i64, input: &NewObligation<'_>) -> laravel::Result<()> {
    if let Some(case_id) = input.legal_case_id {
        let exists = LegalCase::query()
            .filter(LegalCase::firm_id.eq(firm_id) & LegalCase::id.eq(case_id))
            .exists()
            .await?;
        if !exists {
            return Err(laravel::abort(404));
        }
    }
    if let Some(contact_id) = input.contact_id {
        let exists = query!("SELECT 1 FROM contacts WHERE firm_id = {firm_id} AND id = {contact_id}")
            .scalar::<i32>()
            .await?
            .is_some();
        if !exists {
            return Err(laravel::abort(404));
        }
    }
    if let Some(document_id) = input.vault_document_id {
        let exists = query!("SELECT 1 FROM vault_documents WHERE firm_id = {firm_id} AND id = {document_id}")
            .scalar::<i32>()
            .await?
            .is_some();
        if !exists {
            return Err(laravel::abort(404));
        }
    }
    if let Some(user_id) = input.responsible_user_id
        && !is_active_member(firm_id, user_id).await?
    {
        return Err(invalid("responsible_user_id", "Escolha um membro ativo do escritório."));
    }
    Ok(())
}

pub(super) async fn is_active_member(firm_id: i64, user_id: i64) -> laravel::Result<bool> {
    Ok(query!(
        "SELECT 1 FROM firm_user WHERE firm_id = {firm_id} AND user_id = {user_id}
            AND active AND status = 'ativo' AND removed_at IS NULL"
    )
    .scalar::<i32>()
    .await?
    .is_some())
}
