use super::*;
use crate::http::handlers::erp::timesheets::{self, NewEntry};

/// Hours for the approver's own timesheet, as a draft they still submit for approval themselves.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LogTimeEntryProposalPayload {
    pub legal_case_id: i64,
    /// `YYYY-MM-DD`.
    pub worked_on: String,
    pub minutes: i64,
    pub description: String,
    pub billable: bool,
}

impl LogTimeEntryProposalPayload {
    /// The timesheet's own entry, after every rule it has for `user`.
    pub async fn checked_entry(&self, user: &User, firm_id: i64) -> laravel::Result<NewEntry> {
        let entry = NewEntry::parse(
            self.legal_case_id,
            Some(&self.worked_on),
            Some(&self.minutes.to_string()),
            Some(&self.description),
            Some(&json!(self.billable)),
        )?;
        timesheets::check_new(user, firm_id, &entry).await?;
        Ok(entry)
    }
}

pub(super) async fn approve_log_time_entry(
    user: &User,
    firm_id: i64,
    proposal: &AgentProposal,
) -> laravel::Result<ProposalDecisionOutcome> {
    let payload: LogTimeEntryProposalPayload = parse_payload(proposal)?;
    ensure_open_case(user, firm_id, payload.legal_case_id).await?;
    let entry = payload.checked_entry(user, firm_id).await?;

    let approval = approval_for(user, firm_id, proposal);
    db::transaction(async |tx| {
        let create = timesheets::create_entry(user, firm_id, &entry);
        commit_approval(tx, &approval, (PROPOSAL_KIND_LOG_TIME_ENTRY, "time_entry"), create).await
    })
    .await
}
