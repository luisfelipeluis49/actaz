//! The check of a registered case (#519). The case is saved first and the warning stands in its dossier until somebody
//! clears it with a reason, so a conflict never costs the person what they typed.

use laravel::db::query;

use crate::models::legal_case::{
    CONFLICT_CLEAR, CONFLICT_INCOMPLETE, CONFLICT_PARTIAL, CONFLICT_POSSIBLE, CONFLICT_RELEASED,
};
use crate::models::{LegalCase, User};

use super::matching::names_somebody;
use super::{Report, screen};

impl Report {
    /// What the dossier says about the case. An incomplete check has its own state: it found nothing out.
    pub fn case_status(&self) -> &'static str {
        if self.message.is_some() {
            CONFLICT_INCOMPLETE
        } else if self.unresolved {
            CONFLICT_POSSIBLE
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
    let opposing_party = legal_case.text().opposing_party;
    let named = opposing_party.is_some_and(|text| names_somebody(&text));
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
