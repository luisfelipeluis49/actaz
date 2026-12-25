use super::*;

pub struct LegalCasePolicy;

#[policy]
impl LegalCasePolicy {
    /// Listing a firm's cases needs `law.cases.view` (which implies an active membership).
    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        Self::has(user, firm_id, VIEW_CASES_PERMISSION).await
    }

    pub async fn view(user: &User, legal_case: &LegalCase) -> bool {
        Self::has(user, legal_case.firm_id, VIEW_CASES_PERMISSION).await
            && LegalCase::can_view(user.id, legal_case).await.unwrap_or(false)
    }

    pub async fn create(user: &User, firm_id: i64) -> bool {
        Self::has(user, firm_id, "law.cases.manage").await
    }

    pub async fn update(user: &User, legal_case: &LegalCase) -> bool {
        Self::has(user, legal_case.firm_id, "law.cases.manage").await
            && LegalCase::can_view(user.id, legal_case).await.unwrap_or(false)
    }

    /// Choosing the level and the team of a case that is not sealed (#519, ADR 0064): editing the case, with an access
    /// of one's own. A sealed case keeps [`Self::manage_sealed`].
    pub async fn manage_access(user: &User, legal_case: &LegalCase) -> bool {
        !legal_case.is_sealed
            && Self::update(user, legal_case).await
            && Self::has_standing_access(user, legal_case).await
    }

    /// Whether the user sees the case without an emergency access (break-glass), which ends after some hours. Whoever
    /// has only that may not give access to anybody, so it cannot become permanent.
    pub async fn has_standing_access(user: &User, legal_case: &LegalCase) -> bool {
        legal_case.is_sealed
            || legal_case.confidentiality_level != LEVEL_CONFIDENCIAL
            || legal_case.responsible_user_id == Some(user.id)
            || CaseMember::is_member(legal_case.id, user.id).await.unwrap_or(false)
            || Self::has(user, legal_case.firm_id, CONFIDENTIAL_VIEW_ALL_PERMISSION).await
            || Self::has(user, legal_case.firm_id, ALL_CASES_PERMISSION).await
    }

    /// Sealing, unsealing and editing the allow-list (`law.cases.sealed.manage`). Firm-level check; handlers
    /// load the case with [`LegalCase::find_visible`] first, so a non-member gets 404.
    pub async fn manage_sealed(user: &User, firm_id: i64) -> bool {
        Self::has(user, firm_id, SEALED_MANAGE_PERMISSION).await
    }

    /// Turning strict secrecy on or off (#99, ADR 0017): a sealed case whose allow-list holds the user, who is a
    /// partner (`law.cases.sealed.manage`) or the case's responsible lawyer. Requiring the allow-list means nobody
    /// can lock themselves out, and a partner who only sees the case through the partner exception can't use it.
    pub async fn manage_strict_seal(user: &User, legal_case: &LegalCase) -> bool {
        legal_case.is_sealed
            && Self::has(user, legal_case.firm_id, VIEW_CASES_PERMISSION).await
            && (Self::has(user, legal_case.firm_id, ALL_CASES_PERMISSION).await
                || (CaseMember::is_member(legal_case.id, user.id).await.unwrap_or(false)
                    && (legal_case.responsible_user_id == Some(user.id)
                        || Self::has(user, legal_case.firm_id, SEALED_MANAGE_PERMISSION).await)))
    }

    // Lifting the secrecy and the LGPD erasure requests (#105).
    /// Recording the lifting of a sealed case's secrecy and releasing it to the firm (#81 F6): editing the case
    /// (`law.cases.manage`) and managing sealed cases (`law.cases.sealed.manage`), on a case the user may see.
    pub async fn lift_secrecy(user: &User, legal_case: &LegalCase) -> bool {
        legal_case.is_sealed
            && Self::has(user, legal_case.firm_id, SEALED_MANAGE_PERMISSION).await
            && Self::update(user, legal_case).await
    }

    /// Registering a data subject's erasure request on the case (`law.erasure_requests.manage`).
    pub async fn handle_erasure_request(user: &User, legal_case: &LegalCase) -> bool {
        Self::has(user, legal_case.firm_id, ERASURE_REQUESTS_PERMISSION).await && Self::view(user, legal_case).await
    }

    /// Authorizing or revoking aggregator monitoring for a sealed case (#204, ADR 0073 amendment):
    /// requires an active Administrator membership in the case's firm and visibility of the case.
    pub async fn manage_sealed_monitoring(user: &User, legal_case: &LegalCase) -> bool {
        Self::is_administrator(user, legal_case.firm_id).await && Self::view(user, legal_case).await
    }

    /// Clearing the possible conflicts of a case with a reason (#519, ADR 0025), like `clear_conflicts` of an
    /// opportunity: an Administrator, or the lawyer who answers for the case. Both must be able to edit it.
    pub async fn clear_conflicts(user: &User, legal_case: &LegalCase) -> bool {
        if !Self::update(user, legal_case).await {
            return false;
        }
        match Self::profile_name(user, legal_case.firm_id).await.as_deref() {
            Some("Administrator") => true,
            Some("AutonomousLawyer") => legal_case.responsible_user_id == Some(user.id),
            _ => false,
        }
    }
}

impl LegalCasePolicy {
    async fn has(user: &User, firm_id: i64, permission: &str) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, permission)
            .await
            .unwrap_or(false)
    }

    async fn is_administrator(user: &User, firm_id: i64) -> bool {
        Self::profile_name(user, firm_id).await.as_deref() == Some("Administrator")
    }

    async fn profile_name(user: &User, firm_id: i64) -> Option<String> {
        let member = FirmUser::active_in_firm(user.id, firm_id).await.ok()??;
        let profile = crate::models::Profile::find(member.profile_id).await.ok()??;
        Some(profile.name)
    }
}
