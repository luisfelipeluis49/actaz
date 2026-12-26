//! The history of a deadline's dates (#519, ADR 0097, `docs/domain/deadline-workflow.md`). Rows are only added: a
//! correction, a date set by hand and a cancellation each keep what stood before, who changed it and why.

use laravel::model::{create, model};
use laravel::prelude::Enum;
use laravel::time::{Timestamp, civil::Date};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::models::Deadline;
use crate::models::deadline_workflow::invalid;
use crate::support::lenient_encrypted::LenientEncrypted;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum DeadlineChangeKind {
    /// New facts and a new count by the engine.
    Corrected,
    /// A date that comes from a decision, not from a count.
    DateSet,
    Cancelled,
    /// A proposal after a calendar change was accepted (#25).
    CalendarAccepted,
    /// Counted again after the source publication changed (#91).
    PublicationRecalculated,
    /// Cancelled after a publication review (#91).
    PublicationCancelled,
    /// The portal intimation of the same act was added (#103, F3).
    PortalAdded,
}

#[model]
pub struct DeadlineChange {
    pub id: i64,
    pub firm_id: i64,
    pub deadline_id: i64,
    pub kind: DeadlineChangeKind,
    pub changed_by_id: Option<i64>,
    #[default]
    #[serde(skip)]
    pub reason_encrypted: LenientEncrypted<String>,
    pub previous_fatal_deadline: Date,
    pub previous_soft_deadline: Date,
    pub fatal_deadline: Date,
    pub soft_deadline: Date,
    /// The facts and the calculation of the previous dates.
    #[serde(skip)]
    pub previous: serde_json::Value,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl DeadlineChange {
    /// Keeps what stood in `before`. Call it in the transaction that changes the deadline.
    pub async fn record(
        kind: DeadlineChangeKind,
        before: &Deadline,
        after: &Deadline,
        changed_by_id: Option<i64>,
        reason: Option<&str>,
    ) -> laravel::Result<DeadlineChange> {
        let change = Box::pin(std::future::IntoFuture::into_future(create!(DeadlineChange {
            firm_id: after.firm_id,
            deadline_id: after.id,
            kind: kind,
            changed_by_id: changed_by_id,
            reason_encrypted: reason.map(str::to_string),
            previous_fatal_deadline: before.fatal_deadline,
            previous_soft_deadline: before.soft_deadline,
            fatal_deadline: after.fatal_deadline,
            soft_deadline: after.soft_deadline,
            previous: facts(before),
        })))
        .await?;
        Ok(change)
    }

    /// The deadline's changes, the last one first.
    pub async fn all_for(deadline: &Deadline) -> laravel::Result<Vec<DeadlineChange>> {
        DeadlineChange::query()
            .filter(DeadlineChange::deadline_id.eq(deadline.id) & DeadlineChange::firm_id.eq(deadline.firm_id))
            .order_by(DeadlineChange::id.desc())
            .get()
            .await
    }

    pub fn reason(&self) -> Option<String> {
        self.reason_encrypted.shown("deadline_changes", self.id)
    }
}

impl Deadline {
    /// What a form was opened on: its dates and its facts, as a fingerprint. A change made by someone else gives
    /// another one, also when the date stays the same; assigning or starting the work does not.
    pub fn revision(&self) -> String {
        let shown = json!([self.fatal_deadline, self.soft_deadline, facts(self)]);
        hex::encode(&Sha256::digest(shown.to_string())[..16])
    }

    /// Refuses a form opened on another revision of this deadline, with the message on `field`. Call it on the locked
    /// row.
    pub fn ensure_seen(&self, revision: Option<&str>, field: &'static str) -> laravel::Result<()> {
        if revision == Some(self.revision().as_str()) {
            return Ok(());
        }
        Err(invalid(
            field,
            "Este prazo mudou enquanto você preenchia. Recarregue a página e confira os dados antes de alterar.",
        ))
    }
}

/// Everything a later change can overwrite.
fn facts(deadline: &Deadline) -> serde_json::Value {
    json!({
        "title": deadline.title,
        "kind": deadline.kind,
        "trigger_kind": deadline.trigger_kind,
        "trigger_date": deadline.trigger_date,
        "availability_date": deadline.availability_date,
        "publication_date": deadline.publication_date,
        "length": deadline.length,
        "unit": deadline.unit,
        "doubled_reason": deadline.doubled_reason,
        "substantive_nature": deadline.substantive_nature,
        "court_ref": deadline.court_ref,
        "alternate_trigger_kind": deadline.alternate_trigger_kind,
        "alternate_trigger_date": deadline.alternate_trigger_date,
        "recess_rule": deadline.recess_rule,
        "soft_offset_days": deadline.soft_offset_days,
        "hand_basis": deadline.hand_basis,
        "calculation": deadline.calculation,
    })
}
