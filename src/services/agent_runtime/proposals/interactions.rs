use laravel::validation::Validate;

use super::*;
use crate::http::handlers::erp::contact_interactions::{self, StoreInteractionInput};

/// An entry for the contact's timeline, with the values of the contact page's own form.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RegisterInteractionProposalPayload {
    pub contact_id: i64,
    pub contact_name: String,
    /// The form's `kind`: `ligacao`, `email`, `reuniao`, `whatsapp`, `nota`, `agendamento` or `documentos`.
    pub channel: String,
    /// `entrada`, `saida` or `interna`.
    pub direction: String,
    /// `YYYY-MM-DDTHH:MM`, São Paulo time.
    pub occurred_at: String,
    pub summary: String,
}

impl RegisterInteractionProposalPayload {
    /// Refuses what the contact page would refuse `user`.
    pub async fn check(&self, user: &User, firm_id: i64) -> laravel::Result<()> {
        let input = self.input();
        input.validate().await?;
        contact_interactions::check_new(user, firm_id, self.contact_id, input).await
    }

    fn input(&self) -> StoreInteractionInput {
        StoreInteractionInput {
            kind: Some(self.channel.clone()),
            direction: Some(self.direction.clone()),
            occurred_at: self.occurred_at.clone(),
            summary: self.summary.clone(),
            for_scheduling: false,
            opportunity_id: None,
        }
    }
}

pub(super) async fn approve_register_interaction(
    user: &User,
    firm_id: i64,
    proposal: &AgentProposal,
) -> laravel::Result<ProposalDecisionOutcome> {
    let payload: RegisterInteractionProposalPayload = parse_payload(proposal)?;
    ensure_active_contact(user, firm_id, payload.contact_id).await?;
    payload.check(user, firm_id).await?;

    let approval = approval_for(user, firm_id, proposal);
    db::transaction(async |tx| {
        // The contact before the proposal, in the order its erasure locks them, so the two never wait for each other.
        contact_interactions::lock_contact(tx, firm_id, payload.contact_id).await?;
        let create = contact_interactions::create_for(user, firm_id, payload.contact_id, payload.input());
        commit_approval(
            tx,
            &approval,
            (PROPOSAL_KIND_REGISTER_INTERACTION, "contact_interaction"),
            create,
        )
        .await
    })
    .await
}
