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

    /// # What may be told on WhatsApp: the one rule of every path that writes there by itself (ADR 0060, #519)
    ///
    /// Condition for the released cases that the WhatsApp assistant may tell this contact about: only those of the
    /// level `normal`. Their texts pass through Meta and a language model. The portal keeps its own, wider rule.
    pub fn told_on_whatsapp(firm_id: i64, contact_id: i64) -> Condition {
        LegalCase::released_to_client(firm_id, contact_id) & LegalCase::confidentiality_level.eq(LEVEL_NORMAL)
    }

    /// Condition for the released cases that [`LegalCase::told_on_whatsapp`] leaves out.
    pub fn kept_from_whatsapp(firm_id: i64, contact_id: i64) -> Condition {
        LegalCase::released_to_client(firm_id, contact_id) & LegalCase::confidentiality_level.ne(LEVEL_NORMAL)
    }

    /// The rule of [`LegalCase::told_on_whatsapp`] for an already loaded case, whoever its client is.
    pub fn may_be_told_on_whatsapp(&self) -> bool {
        self.is_released_to_client() && self.text_may_leave()
    }

    /// Whether text of the case may go to WhatsApp or, for its client, to a language model, once it is released.
    pub fn text_may_leave(&self) -> bool {
        self.can_be_released_to_client() && self.confidentiality_level == LEVEL_NORMAL
    }
}
