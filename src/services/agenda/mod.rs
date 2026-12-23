//! The shared agenda (`docs/domain/agenda.md`): what a viewer may see of it, and the rules for what goes into it. The
//! agenda pages, Início and the assistant all use it.

pub mod appointments;
pub mod court;
pub mod items;

use std::collections::HashMap;

use crate::models::task::{CASES_VIEW_PERMISSION, has_permission};
use crate::models::{FirmUser, LegalCase, User};
use crate::support::validation::field_error;

/// What the current request may see; shared by the board and the merged agenda items.
pub struct AgendaScope {
    pub firm_id: i64,
    /// The viewer, for the sealed-case visibility helper (`LegalCase::visible_ids`, #28).
    pub user_id: i64,
    pub area: Option<String>,
    pub assignee_id: Option<i64>,
    pub legal_case_id: Option<i64>,
    pub can_view_cases: bool,
    pub member_names: HashMap<i64, String>,
    pub case_titles: HashMap<i64, String>,
}

impl AgendaScope {
    pub fn member_name(&self, user_id: Option<i64>) -> Option<String> {
        user_id.and_then(|id| self.member_names.get(&id).cloned())
    }

    pub fn case_title(&self, legal_case_id: Option<i64>) -> Option<String> {
        legal_case_id.and_then(|id| self.case_titles.get(&id).cloned())
    }

    /// IDs of the cases this viewer may see (sealed cases only for their allow-list, #28).
    pub fn visible_case_ids(&self) -> laravel::db::Builder {
        LegalCase::visible_ids(self.user_id, self.firm_id)
    }
}

/// Rejects an assignee who is not an active member of the firm.
pub async fn ensure_member(firm_id: i64, user_id: Option<i64>, field: &str) -> laravel::Result<()> {
    let Some(user_id) = user_id else {
        return Ok(());
    };
    if FirmUser::active_in_firm(user_id, firm_id).await?.is_none() {
        return Err(field_error(field, "Selecione um membro ativo do escritório."));
    }
    Ok(())
}

/// Rejects a case from another firm, a sealed case the user is not authorised for (#28), or any case when the
/// user may not view cases (`law.cases.view`). All get the same message, so it can't probe for sealed cases.
pub async fn ensure_linkable_case(user: &User, firm_id: i64, legal_case_id: Option<i64>) -> laravel::Result<()> {
    if legal_case_id.is_none() {
        return Ok(());
    }
    let visible = LegalCase::can_view_id(user.id, firm_id, legal_case_id).await?;
    if !visible || !has_permission(user.id, firm_id, CASES_VIEW_PERMISSION).await {
        return Err(field_error("legal_case_id", "Selecione um processo do escritório."));
    }
    Ok(())
}
