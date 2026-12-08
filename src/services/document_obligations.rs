//! Expiration and obligation alerts (#68, ADR 0067).
//!
//! Dates that matter for documents and contracts: renewals, powers of attorney, certificates, payment and filing
//! obligations. Due dates are civil dates in America/Sao_Paulo. They are NOT procedural deadlines: there is no court
//! calendar and nothing here touches the deadline engine (ADR 0011). No LLM is called anywhere in this module.
//!
//! Recurrence is anchored on the series start (`series_start_on`), so a monthly series that starts on 31 January
//! goes 29 February, 31 March, and never drifts. Alerts fire for one slot at a time (the tightest lead time that
//! still applies), and every slot is claimed once per occurrence in `document_obligation_alerts`.

use laravel::db::{self, query};
use laravel::time::civil::Date;
use laravel::time::{Timestamp, ToSpan};
use serde::Serialize;
use serde_json::json;

use crate::models::document_obligation::{
    DEFAULT_LEAD_DAYS, DocumentObligation, KINDS, MANAGE_PERMISSION, MAX_SNOOZE_DAYS, MAX_SNOOZES,
    RECURRENCE_CUSTOM_DAYS, RECURRENCE_MONTHLY, RECURRENCE_NONE, RECURRENCE_YEARLY, STATUS_ABERTA, STATUS_CANCELADA,
    STATUS_CUMPRIDA, STATUS_RENOVADA,
};
use crate::models::{Firm, FirmUser, LegalCase, User, VaultDocument, record_activity};
use crate::services::follow_ups::sao_paulo_date;

pub const SUBJECT_TYPE: &str = "DocumentObligation";
pub const NOTIFICATION_KIND: &str = "vencimento.alerta";
/// PostgreSQL advisory lock key reserved for the daily obligation sweep.
pub const SWEEP_LOCK_KEY: i64 = 0x4143_5441_5a00_0068;
pub const MAX_LEAD_DAYS: i64 = 90;
pub const MAX_LEAD_TIMES: usize = 6;
/// Notifications, weeks: one overdue alert per week until the obligation is closed.
const OVERDUE_PERIOD_DAYS: i64 = 7;

// ---------------------------------------------------------------------------------------------------------------------
// Civil-date arithmetic (pure; unit tested in tests/document_obligations.rs)
// ---------------------------------------------------------------------------------------------------------------------

/// Proleptic Gregorian day number, so differences in days are exact and never depend on the time zone.
fn day_number(date: Date) -> i64 {
    let (year, month, day) = (i64::from(date.year()), i64::from(date.month()), i64::from(date.day()));
    let a = (14 - month) / 12;
    let y = year + 4800 - a;
    let m = month + 12 * a - 3;
    day + (153 * m + 2) / 5 + 365 * y + y / 4 - y / 100 + y / 400 - 32045
}

/// Whole civil days from `from` to `to` (negative when `to` is earlier).
pub fn days_between(from: Date, to: Date) -> i64 {
    day_number(to) - day_number(from)
}

/// Moves `anchor` by `months` calendar months, keeping its day number when the target month has it and otherwise
/// clamping to the month's last day (31 Jan + 1 month = 28/29 Feb; 29 Feb + 12 months = 28 Feb of a common year).
/// Unlike Civil Code art. 132 §3º, it never rolls into the next month, because a renewal must not slip past its month.
pub fn add_months_clamped(anchor: Date, months: i64) -> Date {
    let total = i64::from(anchor.year()) * 12 + (i64::from(anchor.month()) - 1) + months;
    let year = total.div_euclid(12);
    let month = total.rem_euclid(12) + 1;
    let (Ok(year), Ok(month)) = (i16::try_from(year), i8::try_from(month)) else {
        return anchor;
    };
    let Ok(first) = Date::new(year, month, 1) else {
        return anchor;
    };
    let day = anchor.day().min(first.last_of_month().day());
    Date::new(year, month, day).unwrap_or(anchor)
}

/// The due date of occurrence `index` (0 is the first one) of a series, always computed from the series start.
/// `None` when the occurrence falls after `ends_on` or the date is out of range.
pub fn occurrence_due_on(
    series_start: Date,
    recurrence_kind: &str,
    interval_days: Option<i32>,
    index: i32,
    ends_on: Option<Date>,
) -> Option<Date> {
    if index < 0 {
        return None;
    }
    let index = i64::from(index);
    let due = match recurrence_kind {
        RECURRENCE_NONE if index == 0 => Some(series_start),
        RECURRENCE_NONE => None,
        RECURRENCE_MONTHLY => Some(add_months_clamped(series_start, index)),
        RECURRENCE_YEARLY => Some(add_months_clamped(series_start, index * 12)),
        RECURRENCE_CUSTOM_DAYS => {
            let interval = i64::from(interval_days?);
            series_start.checked_add((interval * index).days()).ok()
        }
        _ => None,
    }?;
    match ends_on {
        Some(end) if due > end => None,
        _ => Some(due),
    }
}

/// The alert slot that applies on `today` for an obligation due on `due_on`, or `None` when no alert is due.
///
/// - Before the due date: the tightest configured lead time that still covers the days left. An obligation created
///   five days out gets the 7-day alert once, never the 30- and 15-day ones too.
/// - On the due date: slot `0`.
/// - After it: one slot per started week of delay (`-1` for days 1 to 7 overdue, `-2` for days 8 to 14, ...), so an
///   overdue obligation repeats once a week until it is closed.
pub fn alert_slot(due_on: Date, today: Date, leads: &[i64]) -> Option<i64> {
    let days_until = days_between(today, due_on);
    if days_until < 0 {
        let days_overdue = -days_until;
        return Some(-((days_overdue + OVERDUE_PERIOD_DAYS - 1) / OVERDUE_PERIOD_DAYS));
    }
    if days_until == 0 {
        return Some(0);
    }
    leads.iter().copied().filter(|lead| *lead >= days_until).min()
}

/// Parses the lead times of an obligation: comma-separated whole days from 1 to 90, at most six, stored ascending.
pub fn parse_lead_days(text: &str) -> Result<Vec<i64>, &'static str> {
    let mut values = Vec::new();
    for part in text.split(',').map(str::trim).filter(|part| !part.is_empty()) {
        let value: i64 = part
            .parse()
            .map_err(|_| "Informe os avisos em dias, separados por vírgula.")?;
        if !(1..=MAX_LEAD_DAYS).contains(&value) {
            return Err("Cada aviso deve ficar entre 1 e 90 dias antes do vencimento.");
        }
        if !values.contains(&value) {
            values.push(value);
        }
    }
    if values.is_empty() {
        return Err("Informe ao menos um aviso em dias.");
    }
    if values.len() > MAX_LEAD_TIMES {
        return Err("Informe no máximo seis avisos.");
    }
    values.sort_unstable();
    Ok(values)
}

/// The lead times stored on a record, falling back to the default when the text is malformed (never expected).
pub fn leads_of(obligation: &DocumentObligation) -> Vec<i64> {
    parse_lead_days(&obligation.lead_days)
        .or_else(|_| parse_lead_days(DEFAULT_LEAD_DAYS))
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------------------------------------------------
// Labels
// ---------------------------------------------------------------------------------------------------------------------

/// pt-BR label of an obligation kind (the translation layer for the notification text and the page).
pub fn kind_label(kind: &str) -> &'static str {
    match kind {
        "vencimento_documento" => "Vencimento de documento",
        "renovacao_contrato" => "Renovação de contrato",
        "validade_procuracao" => "Validade de procuração",
        "validade_certidao" => "Validade de certidão",
        "obrigacao_pagamento" => "Obrigação de pagamento",
        "obrigacao_entrega" => "Obrigação de entrega",
        _ => "Outro vencimento",
    }
}

fn format_date(date: Date) -> String {
    format!("{:02}/{:02}/{:04}", date.day(), date.month(), date.year())
}

/// Notification text: the kind, the due date and the days left. Never the title, notes or document content (ADR 0067).
fn alert_body(days_until: i64, due_on: Date) -> String {
    let date = format_date(due_on);
    match days_until {
        0 => format!("Vence hoje ({date})."),
        n if n > 0 => format!("Vence em {n} {} ({date}).", if n == 1 { "dia" } else { "dias" }),
        n => {
            let overdue = -n;
            format!(
                "Vencido em {date}, há {overdue} {}.",
                if overdue == 1 { "dia" } else { "dias" }
            )
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Input and visibility
// ---------------------------------------------------------------------------------------------------------------------

/// What a user may create or change: validated by the handler, checked against the firm here.
pub struct NewObligation<'a> {
    pub kind: &'a str,
    pub title: &'a str,
    pub notes: Option<&'a str>,
    pub legal_case_id: Option<i64>,
    pub contact_id: Option<i64>,
    pub vault_document_id: Option<i64>,
    pub due_on: Date,
    pub recurrence_kind: &'a str,
    pub recurrence_interval_days: Option<i32>,
    pub recurrence_ends_on: Option<Date>,
    pub lead_days: &'a [i64],
    pub responsible_user_id: Option<i64>,
}

/// A row as the page shows it, with the document visibility already applied.
#[derive(Serialize)]
pub struct ObligationView {
    pub id: i64,
    pub kind: String,
    pub kind_label: &'static str,
    pub title: String,
    pub notes: Option<String>,
    pub legal_case_id: Option<i64>,
    pub contact_id: Option<i64>,
    pub vault_document_id: Option<i64>,
    pub due_on: Date,
    pub occurrence_index: i32,
    pub recurrence_kind: String,
    pub recurrence_interval_days: Option<i32>,
    pub recurrence_ends_on: Option<Date>,
    pub lead_days: Vec<i64>,
    pub responsible_user_id: Option<i64>,
    pub status: String,
    pub snoozed_until: Option<Date>,
    pub snooze_count: i32,
    pub revision: i64,
}

fn decrypt(value: &laravel::crypt::Encrypted<String>) -> laravel::Result<String> {
    Ok(value.as_str().to_string())
}

/// The firm's obligations this user may see. A case-linked row needs case visibility (sealed, confidential, and
/// strict-secrecy rules included) and a document-linked row needs document visibility. A standalone row goes to its
/// responsible member and to users with `vencimentos.gerir`.
pub async fn visible_to(user: &User, firm_id: i64) -> laravel::Result<Vec<DocumentObligation>> {
    let manager = FirmUser::user_has_permission(user.id, firm_id, MANAGE_PERMISSION)
        .await
        .unwrap_or(false);
    let visible_case = DocumentObligation::legal_case_id.is_in(LegalCase::visible_ids(user.id, firm_id));
    let standalone = if manager {
        DocumentObligation::legal_case_id.is_null()
    } else {
        DocumentObligation::legal_case_id.is_null() & DocumentObligation::responsible_user_id.eq(user.id)
    };
    let rows = DocumentObligation::query()
        .filter(DocumentObligation::firm_id.eq(firm_id) & (standalone | visible_case))
        .order_by(DocumentObligation::due_on.asc())
        .order_by(DocumentObligation::id.asc())
        .get()
        .await?;

    let mut visible = Vec::with_capacity(rows.len());
    for row in rows {
        if let Some(document_id) = row.vault_document_id
            && !document_visible_to(user, firm_id, document_id).await?
        {
            continue;
        }
        visible.push(row);
    }
    Ok(visible)
}

/// Whether a user may see one Vault document (the same rule the Cofre applies).
pub async fn document_visible_to(user: &User, firm_id: i64, document_id: i64) -> laravel::Result<bool> {
    let document = VaultDocument::query()
        .filter(VaultDocument::firm_id.eq(firm_id) & VaultDocument::id.eq(document_id))
        .first()
        .await?;
    match document {
        Some(document) => document.is_visible_to(user).await,
        None => Ok(false),
    }
}

impl ObligationView {
    pub fn is_open(&self) -> bool {
        self.status == STATUS_ABERTA
    }
}

/// The page view of a visible row.
pub fn view_of(row: &DocumentObligation, title: String, notes: Option<String>) -> ObligationView {
    ObligationView {
        id: row.id,
        kind: row.kind.clone(),
        kind_label: kind_label(&row.kind),
        title,
        notes,
        legal_case_id: row.legal_case_id,
        contact_id: row.contact_id,
        vault_document_id: row.vault_document_id,
        due_on: row.due_on,
        occurrence_index: row.occurrence_index,
        recurrence_kind: row.recurrence_kind.clone(),
        recurrence_interval_days: row.recurrence_interval_days,
        recurrence_ends_on: row.recurrence_ends_on,
        lead_days: leads_of(row),
        responsible_user_id: row.responsible_user_id,
        status: row.status.clone(),
        snoozed_until: row.snoozed_until,
        snooze_count: row.snooze_count,
        revision: row.revision,
    }
}

/// Decrypts the visible rows for the page. Titles and notes are decrypted only here, after the visibility check.
pub async fn views_for(user: &User, firm_id: i64) -> laravel::Result<Vec<ObligationView>> {
    let mut views = Vec::new();
    for row in visible_to(user, firm_id).await? {
        let title = decrypt(&row.title_encrypted)?;
        let notes = row.notes_encrypted.as_ref().map(decrypt).transpose()?;
        views.push(view_of(&row, title, notes));
    }
    Ok(views)
}

// ---------------------------------------------------------------------------------------------------------------------
// Writes
// ---------------------------------------------------------------------------------------------------------------------

#[derive(laravel::db::FromRow)]
struct LockedRow {
    status: String,
    revision: i64,
    series_start_on: Date,
    occurrence_index: i32,
    recurrence_kind: String,
    recurrence_interval_days: Option<i32>,
    recurrence_ends_on: Option<Date>,
    snooze_count: i32,
}

/// Locks the row of this firm and returns it, or 404 for a missing or foreign row.
async fn lock(firm_id: i64, id: i64) -> laravel::Result<LockedRow> {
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

fn check_revision(row: &LockedRow, expected: i64) -> laravel::Result<()> {
    if row.revision != expected {
        return Err(laravel::abort_with(
            409,
            "Este vencimento foi alterado em outra aba. Recarregue a página e tente novamente.",
        ));
    }
    Ok(())
}

fn check_open(row: &LockedRow) -> laravel::Result<()> {
    if row.status != STATUS_ABERTA {
        return Err(laravel::abort_with(409, "Este vencimento já foi encerrado."));
    }
    Ok(())
}

async fn log_event(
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

/// Validates the input against the firm and inserts the obligation with its first `created` event.
pub async fn create(firm_id: i64, actor_user_id: i64, input: NewObligation<'_>) -> laravel::Result<i64> {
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
    validate_recurrence(&input)?;
    check_firm_links(firm_id, &input).await?;

    let title_encrypted = laravel::crypt::encrypt_string(title)?;
    let notes_encrypted = input
        .notes
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(laravel::crypt::encrypt_string)
        .transpose()?;
    let lead_days = input.lead_days.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
    let recurrence_kind = input.recurrence_kind;
    let interval = input.recurrence_interval_days;
    let ends_on = input.recurrence_ends_on;
    let due_on = input.due_on;
    let (kind, legal_case_id, contact_id, vault_document_id, responsible_user_id) = (
        input.kind,
        input.legal_case_id,
        input.contact_id,
        input.vault_document_id,
        input.responsible_user_id,
    );
    let id = db::transaction(async |_| {
        let id = query!(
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
        .ok_or_else(|| laravel::abort(500))?;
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
        Ok::<_, laravel::Error>(id)
    })
    .await?;
    Ok(id)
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

async fn is_active_member(firm_id: i64, user_id: i64) -> laravel::Result<bool> {
    Ok(query!(
        "SELECT 1 FROM firm_user WHERE firm_id = {firm_id} AND user_id = {user_id}
            AND active AND status = 'ativo' AND removed_at IS NULL"
    )
    .scalar::<i32>()
    .await?
    .is_some())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Closing {
    Cumprida,
    Renovada,
    Cancelada,
}

impl Closing {
    fn status(self) -> &'static str {
        match self {
            Closing::Cumprida => STATUS_CUMPRIDA,
            Closing::Renovada => STATUS_RENOVADA,
            Closing::Cancelada => STATUS_CANCELADA,
        }
    }
}

/// Closes an open obligation (cumprida, renovada or cancelada) under the row lock, after the revision check.
/// Renovada also creates the next occurrence: the next recurrence date, or `next_due_on` for a one-off obligation.
/// Returns the id of the created successor, if any.
pub async fn close(
    firm_id: i64,
    actor_user_id: i64,
    id: i64,
    revision: i64,
    closing: Closing,
    reason: Option<&str>,
    next_due_on: Option<Date>,
) -> laravel::Result<Option<i64>> {
    let reason = reason.map(str::trim).filter(|value| !value.is_empty());
    if closing == Closing::Cancelada && reason.is_none() {
        return Err(invalid("reason", "Informe o motivo do cancelamento."));
    }
    let status = closing.status();
    db::transaction(async |_| {
        let row = lock(firm_id, id).await?;
        check_revision(&row, revision)?;
        check_open(&row)?;

        query!(
            "UPDATE document_obligations
                SET status = {status}, closed_at = now(), closed_by_user_id = {actor_user_id},
                    updated_by_user_id = {actor_user_id}, revision = revision + 1, updated_at = now()
                WHERE firm_id = {firm_id} AND id = {id}"
        )
        .update()
        .await?;
        log_event(
            firm_id,
            id,
            status,
            Some(STATUS_ABERTA),
            Some(status),
            actor_user_id,
            reason,
        )
        .await?;
        record_activity(
            Some(firm_id),
            Some(actor_user_id),
            &format!("document_obligation.{status}"),
            Some(SUBJECT_TYPE),
            Some(id),
            json!({ "to_status": status }),
        )
        .await?;

        if closing != Closing::Renovada {
            return Ok(None);
        }
        let successor = successor_of(&row, next_due_on)?;
        let Some((series_start, index, due)) = successor else {
            return Err(invalid("next_due_on", "Informe a nova data de vencimento."));
        };
        let new_id = query!(
            "INSERT INTO document_obligations
                (firm_id, kind, title_encrypted, notes_encrypted, legal_case_id, contact_id, vault_document_id,
                 due_on, series_start_on, occurrence_index, recurrence_kind, recurrence_interval_days,
                 recurrence_ends_on, lead_days, responsible_user_id, status, renewed_from_id,
                 created_by_user_id, updated_by_user_id)
                SELECT firm_id, kind, title_encrypted, notes_encrypted, legal_case_id, contact_id,
                    vault_document_id, {due}::date, {series_start}::date, {index}::integer, recurrence_kind,
                    recurrence_interval_days, recurrence_ends_on, lead_days, responsible_user_id, {STATUS_ABERTA},
                    id, {actor_user_id}::bigint, {actor_user_id}::bigint
                FROM document_obligations WHERE firm_id = {firm_id} AND id = {id}
                RETURNING id"
        )
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(500))?;
        log_event(
            firm_id,
            new_id,
            "created",
            None,
            Some(STATUS_ABERTA),
            actor_user_id,
            None,
        )
        .await?;
        log_event(
            firm_id,
            id,
            "renewed_to",
            Some(status),
            Some(status),
            actor_user_id,
            None,
        )
        .await?;
        record_activity(
            Some(firm_id),
            Some(actor_user_id),
            "document_obligation.renewed",
            Some(SUBJECT_TYPE),
            Some(new_id),
            json!({ "renewed_from_id": id }),
        )
        .await?;
        Ok(Some(new_id))
    })
    .await
}

/// `(series_start, occurrence_index, due_on)` of the next occurrence of a closed row, or `None` when it has none.
fn successor_of(row: &LockedRow, next_due_on: Option<Date>) -> laravel::Result<Option<(Date, i32, Date)>> {
    if row.recurrence_kind == RECURRENCE_NONE {
        return Ok(next_due_on.map(|due| (due, 0, due)));
    }
    let index = row.occurrence_index + 1;
    let due = occurrence_due_on(
        row.series_start_on,
        &row.recurrence_kind,
        row.recurrence_interval_days,
        index,
        row.recurrence_ends_on,
    );
    match due {
        Some(due) => Ok(Some((row.series_start_on, index, due))),
        // Past the recurrence end: the series is finished, so there is no successor.
        None if row.recurrence_ends_on.is_some() => Ok(None),
        None => Err(laravel::abort(500)),
    }
}

/// Snoozes the alerts of an open obligation until `until` (bounded by ADR 0067). Requires a reason.
pub async fn snooze(
    firm_id: i64,
    actor_user_id: i64,
    id: i64,
    revision: i64,
    until: Date,
    reason: &str,
) -> laravel::Result<()> {
    let reason = reason.trim();
    if reason.is_empty() || reason.chars().count() > 255 {
        return Err(invalid(
            "reason",
            "Informe o motivo do adiamento, com até 255 caracteres.",
        ));
    }
    let today = sao_paulo_date(laravel::now().timestamp())?;
    let latest = today
        .checked_add(MAX_SNOOZE_DAYS.days())
        .map_err(|_| laravel::abort(500))?;
    if until <= today || until > latest {
        return Err(invalid("snoozed_until", "O adiamento deve ser de 1 a 14 dias."));
    }
    db::transaction(async |_| {
        let row = lock(firm_id, id).await?;
        check_revision(&row, revision)?;
        check_open(&row)?;
        if row.snooze_count >= MAX_SNOOZES {
            return Err(invalid(
                "snoozed_until",
                "Este vencimento já foi adiado o número máximo de vezes.",
            ));
        }
        query!(
            "UPDATE document_obligations
                SET snoozed_until = {until}, snooze_count = snooze_count + 1, updated_by_user_id = {actor_user_id},
                    revision = revision + 1, updated_at = now()
                WHERE firm_id = {firm_id} AND id = {id}"
        )
        .update()
        .await?;
        log_event(firm_id, id, "snoozed", None, None, actor_user_id, Some(reason)).await?;
        record_activity(
            Some(firm_id),
            Some(actor_user_id),
            "document_obligation.snoozed",
            Some(SUBJECT_TYPE),
            Some(id),
            json!({ "snoozed_until": until.to_string() }),
        )
        .await?;
        Ok::<_, laravel::Error>(())
    })
    .await
}

/// Moves the responsibility to another active member of the firm (stale-tab guarded).
pub async fn reassign(
    firm_id: i64,
    actor_user_id: i64,
    id: i64,
    revision: i64,
    responsible_user_id: i64,
) -> laravel::Result<()> {
    if !is_active_member(firm_id, responsible_user_id).await? {
        return Err(invalid("responsible_user_id", "Escolha um membro ativo do escritório."));
    }
    db::transaction(async |_| {
        let row = lock(firm_id, id).await?;
        check_revision(&row, revision)?;
        check_open(&row)?;
        query!(
            "UPDATE document_obligations
                SET responsible_user_id = {responsible_user_id}, updated_by_user_id = {actor_user_id},
                    revision = revision + 1, updated_at = now()
                WHERE firm_id = {firm_id} AND id = {id}"
        )
        .update()
        .await?;
        log_event(firm_id, id, "reassigned", None, None, actor_user_id, None).await?;
        record_activity(
            Some(firm_id),
            Some(actor_user_id),
            "document_obligation.reassigned",
            Some(SUBJECT_TYPE),
            Some(id),
            json!({ "responsible_user_id": responsible_user_id }),
        )
        .await?;
        Ok::<_, laravel::Error>(())
    })
    .await
}

// ---------------------------------------------------------------------------------------------------------------------
// Daily sweep
// ---------------------------------------------------------------------------------------------------------------------

#[derive(Default, Debug)]
pub struct SweepReport {
    pub claimed: u32,
    pub notified: u32,
}

#[derive(laravel::db::FromRow)]
struct Candidate {
    id: i64,
}

/// Creates the due alerts of every firm. Idempotent: each (obligation, due date, slot) is claimed once. Concurrent
/// workers share the advisory lock; a retry finds the claim and sends nothing.
pub async fn sweep(now: Timestamp) -> laravel::Result<SweepReport> {
    let mut lock = db::default_connection()?.outside_transaction().begin().await?;
    let acquired = lock
        .query("SELECT pg_try_advisory_xact_lock($1)")
        .bind(SWEEP_LOCK_KEY)
        .scalar::<bool>()
        .await?
        .ok_or_else(|| laravel::abort(500))?;
    let mut report = SweepReport::default();
    if !acquired {
        lock.commit().await?;
        return Ok(report);
    }
    let today = sao_paulo_date(now)?;
    for firm in Firm::query().order_by(Firm::id.asc()).get().await? {
        Box::pin(sweep_firm(firm.id, today, &mut report)).await?;
    }
    lock.commit().await?;
    Ok(report)
}

async fn sweep_firm(firm_id: i64, today: Date, report: &mut SweepReport) -> laravel::Result<()> {
    // Only obligations that could alert today: due within the longest lead time, or already overdue.
    let horizon = today
        .checked_add(MAX_LEAD_DAYS.days())
        .map_err(|_| laravel::abort(500))?;
    let candidates = query!(
        "SELECT id FROM document_obligations
            WHERE firm_id = {firm_id} AND status = 'aberta' AND due_on <= {horizon}
                AND (snoozed_until IS NULL OR snoozed_until <= {today})
            ORDER BY id"
    )
    .select_as::<Candidate>()
    .await?;
    for candidate in candidates {
        let outcome = Box::pin(db::transaction(async |_| process(firm_id, candidate.id, today).await)).await?;
        if let Some((claimed, notified)) = outcome {
            report.claimed += u32::from(claimed);
            report.notified += notified;
        }
    }
    Ok(())
}

#[derive(laravel::db::FromRow)]
struct DueRow {
    kind: String,
    due_on: Date,
    lead_days: String,
    responsible_user_id: Option<i64>,
    legal_case_id: Option<i64>,
    vault_document_id: Option<i64>,
}

/// Claims the current slot of one obligation and notifies its recipients, all in the caller's transaction.
/// Returns `Some((claimed, notified_count))`, or `None` when nothing is due.
async fn process(firm_id: i64, id: i64, today: Date) -> laravel::Result<Option<(bool, u32)>> {
    let rows = query!(
        "SELECT id, kind, due_on, lead_days, responsible_user_id, legal_case_id, vault_document_id
            FROM document_obligations
            WHERE firm_id = {firm_id} AND id = {id} AND status = 'aberta'
                AND (snoozed_until IS NULL OR snoozed_until <= {today})
            FOR UPDATE"
    )
    .select_as::<DueRow>()
    .await?;
    let Some(row) = rows.into_iter().next() else {
        return Ok(None);
    };
    let due_on = row.due_on;
    let leads = parse_lead_days(&row.lead_days).unwrap_or_default();
    let Some(slot) = alert_slot(row.due_on, today, &leads) else {
        return Ok(None);
    };
    let claimed = query!(
        "INSERT INTO document_obligation_alerts (firm_id, obligation_id, due_on, slot)
            VALUES ({firm_id}, {id}, {due_on}, {slot})
            ON CONFLICT (firm_id, obligation_id, due_on, slot) DO NOTHING
            RETURNING id"
    )
    .scalar::<i64>()
    .await?;
    if claimed.is_none() {
        return Ok(None);
    }

    let days_until = days_between(today, due_on);
    let recipients = recipients_for(firm_id, &row).await?;
    let title = format!("Vencimento: {}", kind_label(&row.kind));
    let body = alert_body(days_until, due_on);
    let link = format!("/erp/juridico/vencimentos?obligation={id}");
    let mut notified = 0_u32;
    for user_id in &recipients.users {
        query!(
            "INSERT INTO in_app_notifications (firm_id, user_id, kind, title, body, link_url)
                VALUES ({firm_id}, {user_id}, {NOTIFICATION_KIND}, {title}, {body}, {link})"
        )
        .statement()
        .await?;
        notified += 1;
    }
    query!(
        "UPDATE document_obligation_alerts SET recipient_count = {notified}
            WHERE firm_id = {firm_id} AND obligation_id = {id} AND due_on = {due_on} AND slot = {slot}"
    )
    .update()
    .await?;
    if !recipients.admins.is_empty() {
        // The responsible member is gone, so the admins who may see the item are told to reassign it.
        let title = format!("Vencimento sem responsável ativo: {}", kind_label(&row.kind));
        for user_id in &recipients.admins {
            query!(
                "INSERT INTO in_app_notifications (firm_id, user_id, kind, title, body, link_url)
                    VALUES ({firm_id}, {user_id}, {NOTIFICATION_KIND}, {title}, {body}, {link})"
            )
            .statement()
            .await?;
            notified += 1;
        }
    }
    Ok(Some((true, notified)))
}

struct Recipients {
    /// Active responsible member and case team, each of whom may see the item.
    users: Vec<i64>,
    /// Admins who may see the item, notified only when the responsible member is gone.
    admins: Vec<i64>,
}

/// Recipients of one obligation. The responsible member (when active) and the case team (the case's responsible lawyer
/// and `case_members`) get the alert. A member who is not active, or who cannot see the case or the document, is never
/// notified. When the responsible member is missing, suspended or removed, the active admins who may see the item get a
/// reassignment notice instead.
async fn recipients_for(firm_id: i64, row: &DueRow) -> laravel::Result<Recipients> {
    let mut candidates: Vec<i64> = Vec::new();
    let mut responsible_gone = true;
    if let Some(responsible) = row.responsible_user_id
        && is_active_member(firm_id, responsible).await?
    {
        candidates.push(responsible);
        responsible_gone = false;
    }
    if let Some(case_id) = row.legal_case_id {
        let team = query!(
            "SELECT user_id FROM case_members WHERE firm_id = {firm_id} AND legal_case_id = {case_id}
             UNION
             SELECT responsible_user_id FROM legal_cases
                WHERE firm_id = {firm_id} AND id = {case_id} AND responsible_user_id IS NOT NULL"
        )
        .select_as::<(i64,)>()
        .await?;
        candidates.extend(team.into_iter().map(|(user_id,)| user_id));
    }
    candidates.sort_unstable();
    candidates.dedup();

    let mut users = Vec::new();
    for user_id in candidates {
        if is_active_member(firm_id, user_id).await? && can_see_row(firm_id, user_id, row).await? {
            users.push(user_id);
        }
    }

    let mut admins = Vec::new();
    if responsible_gone {
        let admin_ids = query!(
            "SELECT member.user_id FROM firm_user AS member
                JOIN profiles ON profiles.id = member.profile_id
                WHERE member.firm_id = {firm_id} AND member.active AND member.status = 'ativo'
                    AND member.removed_at IS NULL AND profiles.name = 'Administrator'
                ORDER BY member.user_id"
        )
        .select_as::<(i64,)>()
        .await?;
        for (user_id,) in admin_ids {
            if !users.contains(&user_id) && can_see_row(firm_id, user_id, row).await? {
                admins.push(user_id);
            }
        }
    }
    Ok(Recipients { users, admins })
}

/// The visibility rule of [`visible_to`], evaluated for one user during a sweep (there is no request user).
async fn can_see_row(firm_id: i64, user_id: i64, row: &DueRow) -> laravel::Result<bool> {
    if let Some(case_id) = row.legal_case_id {
        let visible = LegalCase::query()
            .filter(LegalCase::id.eq(case_id) & LegalCase::disclosure_visibility(user_id, firm_id))
            .exists()
            .await?;
        if !visible {
            return Ok(false);
        }
    }
    if let Some(document_id) = row.vault_document_id {
        let Some(user) = User::query().filter(User::id.eq(user_id)).first().await? else {
            return Ok(false);
        };
        return document_visible_to(&user, firm_id, document_id).await;
    }
    Ok(true)
}

// ---------------------------------------------------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------------------------------------------------

/// A field error shown under its input (pt-BR messages from the caller).
pub fn invalid(field: &str, message: &str) -> laravel::Error {
    let mut errors = laravel::validation::InvalidInput::new();
    errors.add(field, message);
    errors.into()
}

/// Re-wraps the encrypted titles, notes and event reasons that were sealed under the previous `APP_KEY`
/// (`sealed:rotate-keys`, ADR 0067). Runs in one transaction, under row locks.
pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        let mut changed = 0_u64;
        let rows = tx
            .query("SELECT firm_id, id, title_encrypted, notes_encrypted FROM document_obligations ORDER BY firm_id, id FOR UPDATE")
            .select_as::<(i64, i64, laravel::crypt::Encrypted<String>, Option<laravel::crypt::Encrypted<String>>)>()
            .await?;
        for (firm_id, id, title, notes) in rows {
            let title_new = if title.uses_previous_key() {
                changed += 1;
                Some(laravel::crypt::encrypt_string(title.as_str())?)
            } else {
                None
            };
            let notes_new = match notes.filter(|value| value.uses_previous_key()) {
                Some(value) => {
                    changed += 1;
                    Some(laravel::crypt::encrypt_string(value.as_str())?)
                }
                None => None,
            };
            if title_new.is_none() && notes_new.is_none() {
                continue;
            }
            // COALESCE keeps the stored ciphertext of the column that did not need a rewrap.
            tx.query("UPDATE document_obligations SET title_encrypted = COALESCE($1, title_encrypted), notes_encrypted = COALESCE($2, notes_encrypted) WHERE firm_id = $3 AND id = $4")
                .bind(title_new)
                .bind(notes_new)
                .bind(firm_id)
                .bind(id)
                .update()
                .await?;
        }
        let events = tx
            .query("SELECT firm_id, id, reason_encrypted FROM document_obligation_events WHERE reason_encrypted IS NOT NULL ORDER BY firm_id, id FOR UPDATE")
            .select_as::<(i64, i64, laravel::crypt::Encrypted<String>)>()
            .await?;
        for (firm_id, id, reason) in events {
            if reason.uses_previous_key() {
                let rewrapped = laravel::crypt::encrypt_string(reason.as_str())?;
                tx.query("UPDATE document_obligation_events SET reason_encrypted = $1 WHERE firm_id = $2 AND id = $3")
                    .bind(rewrapped)
                    .bind(firm_id)
                    .bind(id)
                    .update()
                    .await?;
                changed += 1;
            }
        }
        Ok::<_, laravel::Error>(changed)
    })
    .await
}
