use laravel::event::Event;

#[derive(Clone, Debug, Event)]
pub struct UserLoggedIn {
    pub firm_id: Option<i64>,
    pub user_id: i64,
    pub email: String,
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
    pub actor_user_id: i64,
    pub contact_id: i64,
    pub interaction_id: i64,
    pub direction: String,
    pub corrects_interaction_id: Option<i64>,
}
