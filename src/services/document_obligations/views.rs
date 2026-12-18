use laravel::time::civil::Date;
use serde::Serialize;

use super::dates::{kind_label, leads_of};
use crate::models::document_obligation::{DocumentObligation, MANAGE_PERMISSION, STATUS_ABERTA};
use crate::models::{FirmUser, LegalCase, User, VaultDocument};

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
