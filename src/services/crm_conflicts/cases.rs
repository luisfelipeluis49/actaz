//! The check of a registered case (#519). The case is saved first and the warning stands in its dossier until somebody
//! clears it with a reason, so a conflict never costs the person what they typed.

use laravel::db::query;
use serde_json::json;

use crate::models::legal_case::{
    CONFLICT_CLEAR, CONFLICT_INCOMPLETE, CONFLICT_PARTIAL, CONFLICT_POSSIBLE, CONFLICT_RELEASED,
};
use crate::models::{LegalCase, User, record_activity};
use crate::support::lenient_encrypted::Unreadable;

use super::party_words::names_somebody;
use super::{Report, screen};

impl Report {
    /// What the dossier says about the case. An incomplete check has its own state: it found nothing out.
    pub fn case_status(&self) -> &'static str {
        if self.message.is_some() {
            CONFLICT_INCOMPLETE
        } else if self.unresolved {
            CONFLICT_POSSIBLE
        } else if self.unreadable_party {
            CONFLICT_PARTIAL
        } else if !self.hits.is_empty() {
            CONFLICT_RELEASED
        } else if self.unreadable_record || self.unnamed_party {
            CONFLICT_PARTIAL
        } else {
            CONFLICT_CLEAR
        }
    }
}

/// Compares the client and the opposing party of the case and keeps the outcome on the case. `None` when it names
/// neither: nothing was compared, so the case has no status. Needs the firm lock (`crm_funnel::lock_funnel`).
pub async fn check_case(legal_case: &LegalCase, actor: &User) -> laravel::Result<Option<Report>> {
    let named = match legal_case.real_text() {
        Ok(text) => text.opposing_party.is_some_and(|text| names_somebody(&text)),
        // Nobody knows whether it names somebody, so the case may not look unchecked or clear (#519).
        Err(Unreadable) => true,
    };
    if legal_case.contact_id.is_none() && !named {
        save_status(legal_case, None).await?;
        return Ok(None);
    }
    let report = screen(legal_case, actor, false).await?.report;
    save_status(legal_case, Some(report.case_status())).await?;
    Ok(Some(report))
}

pub async fn save_status(legal_case: &LegalCase, status: Option<&str>) -> laravel::Result<()> {
    let (firm_id, id) = (legal_case.firm_id, legal_case.id);
    query!("UPDATE legal_cases SET conflict_status = {status} WHERE firm_id = {firm_id} AND id = {id}")
        .update()
        .await?;
    Ok(())
}

/// Written when a merge gave the case another client.
pub const CONFLICT_RESET: &str = "legal_case.conflict_reset";

/// The cases of this client go to another contact, with other names and documents, so what was checked or cleared says
/// nothing about them any more. For the merge of two contacts, before it moves the cases.
pub async fn forget_client_checks(firm_id: i64, contact_id: i64, actor: &User) -> laravel::Result<()> {
    let cases = query!(
        "UPDATE legal_cases SET conflict_status = NULL
         WHERE firm_id = {firm_id} AND contact_id = {contact_id} AND conflict_status IS NOT NULL RETURNING id"
    )
    .select_as::<(i64,)>()
    .await?;
    for (id,) in cases {
        let subject = Some("LegalCase");
        record_activity(
            Some(firm_id),
            Some(actor.id),
            CONFLICT_RESET,
            subject,
            Some(id),
            json!({}),
        )
        .await?;
    }
    Ok(())
}

/// Whether the case waits for a new check because its client was merged into another contact.
pub async fn asks_again(legal_case: &LegalCase) -> laravel::Result<bool> {
    if legal_case.conflict_status.is_some() || legal_case.contact_id.is_none() {
        return Ok(false);
    }
    let (firm_id, id) = (legal_case.firm_id, legal_case.id);
    let last = query!(
        "SELECT action FROM activity_log
         WHERE firm_id = {firm_id} AND subject_type = 'LegalCase' AND subject_id = {id}
           AND action LIKE 'legal_case.conflict_%' ORDER BY id DESC LIMIT 1"
    )
    .scalar::<String>()
    .await?;
    Ok(last.as_deref() == Some(CONFLICT_RESET))
}
