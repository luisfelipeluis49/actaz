use laravel::event::Event;

#[derive(Clone, Debug, Event)]
pub struct UserLoggedIn {
    pub firm_id: Option<i64>,
    pub user_id: i64,
}

#[derive(Clone, Debug, Event)]
pub struct UserProfileUpdated {
    pub firm_id: i64,
    pub actor_user_id: i64,
    pub target_user_id: i64,
    pub profile_id: i64,
}

#[derive(Clone, Debug, Event)]
pub struct ContactCreated {
    pub firm_id: i64,
    pub actor_user_id: Option<i64>,
    pub contact_id: i64,
    pub source: String,
}

/// Carries internal references only. Follow-ups (#36) treat a new inbound entry as a reply.
#[derive(Clone, Debug, Event)]
pub struct ContactInteractionLogged {
    pub firm_id: i64,
    pub actor_user_id: Option<i64>,
    pub contact_id: i64,
    pub interaction_id: i64,
    pub direction: String,
    pub corrects_interaction_id: Option<i64>,
    pub opportunity_id: Option<i64>,
}

#[derive(Clone, Debug, Event)]
pub struct OpportunityStageChanged {
    pub firm_id: i64,
    pub opportunity_id: i64,
    pub from_stage_id: i64,
    pub to_stage_id: i64,
}

/// Contains only resource identifiers. Consumers load current state in the firm scope.
#[derive(Clone, Debug, Event)]
pub struct OpportunityWon {
    pub firm_id: i64,
    pub opportunity_id: i64,
}

/// Follow-ups (#36) cancel pending reminders when an opportunity is lost.
#[derive(Clone, Debug, Event)]
pub struct OpportunityLost {
    pub firm_id: i64,
    pub opportunity_id: i64,
}

/// The proposal audit event carries identifiers and the transition only.
#[derive(Clone, Debug, Event)]
pub struct ProposalChanged {
    pub firm_id: i64,
    pub opportunity_id: i64,
    pub proposal_id: i64,
    pub actor_user_id: Option<i64>,
    pub kind: crate::models::proposal::ProposalEventKind,
}

/// A client document waits for its automatic validation (#60). Its listener queues the job at dispatch.
#[derive(Clone, Debug, Event)]
pub struct DocumentValidationRequested {
    pub firm_id: i64,
    pub user_id: Option<i64>,
    pub requirement_id: i64,
    pub vault_document_id: i64,
}
