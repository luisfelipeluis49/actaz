use laravel::event::Event;

use super::*;

/// The text of a case was sealed, sealed again or unsealed. Dispatched inside the transaction that writes it, before
/// anything but the case and its publications follows. `services::case_sealing` does the rest at dispatch.
#[derive(Clone, Debug, Event)]
pub struct CaseSealingChanged {
    pub firm_id: i64,
    pub legal_case_id: i64,
    pub sealed: bool,
}

/// The text of a case was saved and is not sealed, so it may be indexed for search again.
#[derive(Clone, Debug, Event)]
pub struct UnsealedCaseSaved {
    pub firm_id: i64,
    pub legal_case_id: i64,
}

/// The columns of a case that change with its sealing, computed before the transaction starts.
struct SealingFields {
    strict_seal: bool,
    portal_enabled: bool,
    portal_status_summary_encrypted: LenientEncrypted<String>,
    confidentiality_level: String,
}

/// Writing sealed state. Callers log `legal_case.sealed` / `legal_case.unsealed` themselves.
impl LegalCase {
    /// Stores `text` (and `is_sealed`) through [`CaseText::stored`]: plain columns, or placeholder plus ciphertext.
    pub async fn write_text(&mut self, text: CaseText, sealed: bool) -> laravel::Result<()> {
        let was_sealed = self.is_sealed;
        let stored = text.stored(self.firm_id, sealed)?;
        // Sealing a case makes it strict by default (owner decision, ADR 0017); a partner or the responsible
        // lawyer may relax it afterwards. Unsealing turns strict secrecy off (#99); callers log
        // `legal_case.strict_seal_disabled`.
        let fields = self.sealing_fields(sealed);
        Box::pin(db::transaction(async |_| {
            self.persist_text(stored, fields, sealed).await?;
            self.follow_sealing(sealed, was_sealed).await
        }))
        .await?;
        if !sealed {
            let _ = UnsealedCaseSaved {
                firm_id: self.firm_id,
                legal_case_id: self.id,
            }
            .dispatch()
            .await;
        }
        Ok(())
    }

    /// Columns that follow the sealing: strictness, the client portal and the confidentiality level.
    fn sealing_fields(&self, sealed: bool) -> SealingFields {
        let was_sealed = self.is_sealed;
        // Sealing a case makes it strict by default (owner decision, ADR 0017); a partner or the responsible
        // lawyer may relax it afterwards. Unsealing turns strict secrecy off (#99); callers log
        // `legal_case.strict_seal_disabled`.
        let strict_seal = sealed && (self.strict_seal || !was_sealed);
        let portal_enabled = !sealed && self.portal_enabled;
        let portal_status_summary_encrypted = if sealed {
            LenientEncrypted::default()
        } else {
            self.portal_status_summary_encrypted.clone()
        };
        let confidentiality_level = if sealed {
            LEVEL_SIGILOSO.to_string()
        } else if was_sealed {
            LEVEL_NORMAL.to_string()
        } else {
            self.confidentiality_level.clone()
        };
        SealingFields {
            strict_seal,
            portal_enabled,
            portal_status_summary_encrypted,
            confidentiality_level,
        }
    }

    async fn persist_text(&mut self, stored: StoredText, fields: SealingFields, sealed: bool) -> laravel::Result<()> {
        let was_sealed = self.is_sealed;
        if sealed {
            db::query!(
                "UPDATE legal_cases SET portal_enabled = false, portal_status_summary_encrypted = NULL
                 WHERE firm_id = {self.firm_id} AND id = {self.id} AND portal_enabled = true"
            )
            .update()
            .await?;
        }
        // The same text keeps its ciphertext. Whoever calls this has read the old text or was given a new one.
        let sealed_text = match stored.sealed_text {
            Some(text) => self.sealed_text.after_form(Some(text)).await?,
            None => LenientEncrypted::default(),
        };
        update!(self {
            is_sealed: sealed,
            confidentiality_level: fields.confidentiality_level,
            strict_seal: fields.strict_seal,
            portal_enabled: fields.portal_enabled,
            portal_status_summary_encrypted: fields.portal_status_summary_encrypted,
            title: stored.title,
            case_number: stored.case_number,
            subject: stored.subject,
            opposing_party: stored.opposing_party,
            description: stored.description,
            sealed_text: sealed_text,
            case_number_index: stored.case_number_index,
        })
        .await?;
        // Sealing again starts a new secrecy: a previous lifting or monitoring opt-in no longer applies (#105, #204).
        if sealed && !was_sealed {
            self.reset_previous_secrecy_state().await?;
        }
        Ok(())
    }

    async fn reset_previous_secrecy_state(&mut self) -> laravel::Result<()> {
        if self.secrecy_lifted_on.is_some() {
            update!(self {
                secrecy_lifted_on: None::<civil::Date>,
                secrecy_lifted_by_user_id: None::<i64>,
                secrecy_lift_decision: None::<String>,
            })
            .await?;
        }
        db::query!(
            "UPDATE legal_cases
                SET sealed_monitoring_opted_in = FALSE,
                    sealed_monitoring_opted_in_at = NULL,
                    sealed_monitoring_opted_in_by = NULL,
                    sealed_monitoring_reason_encrypted = NULL
                WHERE firm_id = {self.firm_id} AND id = {self.id}"
        )
        .update()
        .await?;
        self.sealed_monitoring_opted_in = false;
        self.sealed_monitoring_opted_in_at = None;
        self.sealed_monitoring_opted_in_by = None;
        self.sealed_monitoring_reason_encrypted = LenientEncrypted::default();
        Ok(())
    }

    /// The case's publications follow it: encrypted while sealed, re-encrypted on key rotation, restored on
    /// unsealing (#28 with #27). Edits of a case that is and stays unsealed leave them alone.
    async fn follow_sealing(&self, sealed: bool, was_sealed: bool) -> laravel::Result<()> {
        if !sealed && !was_sealed {
            return Ok(());
        }
        let (firm_id, id) = (self.firm_id, self.id);
        Box::pin(crate::models::Publication::reseal_for_case(firm_id, id, sealed)).await?;
        // Everything else that holds the case's text follows in this transaction, or the whole write fails.
        CaseSealingChanged {
            firm_id,
            legal_case_id: id,
            sealed,
        }
        .dispatch()
        .await
    }

    /// Seals the case: encrypts its text and puts the actor and the responsible lawyer on the allow-list.
    pub async fn seal(&mut self, actor_id: i64) -> laravel::Result<()> {
        let text = self.text_for_act()?;
        self.write_text(text, true).await?;
        self.add_initial_members(actor_id).await?;
        Ok(())
    }

    /// Puts whoever restricted the case and its responsible lawyer on the allow-list (#28). Returns who was not on it
    /// before, for the activity log.
    pub async fn add_initial_members(&self, actor_id: i64) -> laravel::Result<Vec<i64>> {
        let mut added = Vec::new();
        for person in [Some(actor_id), self.responsible_user_id].into_iter().flatten() {
            if CaseMember::add(self.firm_id, self.id, person, Some(actor_id)).await? {
                added.push(person);
            }
        }
        Ok(added)
    }

    /// Unseals the case: the text goes back to the plain columns. The allow-list rows are kept (unused while
    /// unsealed) so sealing again restores the same members; see `docs/domain/sealed-cases.md`.
    pub async fn unseal(&mut self) -> laravel::Result<()> {
        let text = self.text_for_act()?;
        self.write_text(text, false).await
    }
}
