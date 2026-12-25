use super::*;

/// # Release to the client portal: the one rule every portal path goes through (ADR 0058)
///
/// Staff release each case (`portal_enabled`). A released case is visible to its own client, `confidencial` ones
/// included: that level limits who inside the firm sees a case (ADR 0064), not the client it belongs to. A case in
/// secrecy (`is_sealed`, `strict_seal` or `sigiloso`) is never released, whatever `portal_enabled` says.
///
/// The rule answers only "may this client open the case?". Movements, deadlines, summaries, explanations and document
/// requests keep their own release.
impl LegalCase {
    /// Condition for `LegalCase` queries: the firm's cases this contact may open in the portal.
    pub fn released_to_client(firm_id: i64, contact_id: i64) -> Condition {
        LegalCase::firm_id.eq(firm_id)
            & LegalCase::contact_id.eq(Some(contact_id))
            & LegalCase::portal_enabled.eq(true)
            & LegalCase::is_sealed.eq(false)
            & LegalCase::strict_seal.eq(false)
            & LegalCase::confidentiality_level.ne(LEVEL_SIGILOSO)
    }

    /// The case if this contact may open it in the portal, otherwise `404` (also for missing and foreign cases).
    pub async fn find_released_to_client(firm_id: i64, contact_id: i64, case_id: i64) -> laravel::Result<LegalCase> {
        LegalCase::query()
            .filter(LegalCase::id.eq(case_id) & LegalCase::released_to_client(firm_id, contact_id))
            .first()
            .await?
            .ok_or_else(|| laravel::abort(404))
    }

    /// The ids of all cases this contact may open in the portal.
    pub async fn ids_released_to_client(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<i64>> {
        let cases = LegalCase::query()
            .filter(LegalCase::released_to_client(firm_id, contact_id))
            .get()
            .await?;
        Ok(cases.into_iter().map(|legal_case| legal_case.id).collect())
    }

    /// The summary the firm wrote for the client. One that cannot be read is left out: the client and the assistant of
    /// the firm get no word about it (#519).
    pub fn summary_for_client(&self) -> Option<String> {
        self.portal_status_summary_encrypted
            .read("legal_cases", self.id)
            .ok()
            .flatten()
            .cloned()
    }

    /// Whether staff may release this case at all: never one in secrecy.
    pub fn can_be_released_to_client(&self) -> bool {
        !self.strict_seal && self.effective_confidentiality_level() != LEVEL_SIGILOSO
    }

    /// The rule of [`LegalCase::released_to_client`] for an already loaded case, whoever its client is.
    pub fn is_released_to_client(&self) -> bool {
        self.portal_enabled && self.can_be_released_to_client()
    }
}
