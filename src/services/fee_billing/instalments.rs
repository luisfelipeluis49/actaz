//! The instalments of a fixed fee. A case can have had more than one fixed fee, and each instalment keeps to its own.
use std::collections::BTreeMap;

use laravel::time::civil::Date;

use super::book::{Due, FeeBook, Source};
use super::terms::{InForce, fixed_ends, same_client};

/// An instalment can be billed this many days before it is due, so the client has time to pay.
const DAYS_BEFORE_DUE: i64 = 30;

#[derive(Debug, Clone)]
pub struct Instalment {
    pub id: i64,
    /// Of which fixed fee it is a part: [`InForce::fixed_version`] when it was planned.
    pub version: i32,
    /// Who had agreed that fee then; `None` for the client of the case.
    pub client_id: Option<i64>,
    /// "Parcela 2 de 4" keeps these when the others are planned again.
    pub number: i32,
    pub total: i32,
    pub due_on: Date,
    pub amount_cents: i64,
}

impl Instalment {
    /// What the client reads.
    pub fn description(&self) -> String {
        match self.total {
            1 => "Honorários contratuais".to_owned(),
            total => format!("Honorários contratuais — parcela {} de {total}", self.number),
        }
    }

    fn source(&self) -> Source {
        Source::Instalment(self.id)
    }
}

/// What a person can do with an instalment in the form of the plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hold {
    /// Plan it again.
    Open,
    /// It belongs to an earlier fee or to another client. It can only be given up.
    Earlier,
    /// Something charges it, or a part of it.
    Charged,
}

impl FeeBook {
    /// What nothing charges yet of this instalment.
    pub fn instalment_rest(&self, part: &Instalment) -> i64 {
        self.rest_cents(part.source(), part.amount_cents)
    }

    pub fn hold(&self, part: &Instalment, today: Date) -> Hold {
        let fee = self.agreed(today);
        if self.is_invoiced(part.source()) || self.charged_cents(part.source()) > 0 {
            return Hold::Charged;
        }
        let client = fee.fixed_client.or(self.client_id);
        let current = part.version == fee.fixed_version && same_client(part.client_id, client);
        if current { Hold::Open } else { Hold::Earlier }
    }

    /// The instalments of which something is left to charge.
    pub fn open_instalments(&self) -> impl Iterator<Item = &Instalment> {
        self.instalments.iter().filter(|part| self.instalment_rest(part) > 0)
    }

    /// The instalments that the form of the plan replaces.
    pub fn editable_instalments(&self, today: Date) -> impl Iterator<Item = &Instalment> {
        let editable = move |part: &&Instalment| self.hold(part, today) == Hold::Open;
        self.instalments.iter().filter(editable)
    }

    /// The instalments of the fixed fee in force.
    fn own_instalments(&self, fee: InForce) -> impl Iterator<Item = &Instalment> {
        self.instalments
            .iter()
            .filter(move |part| part.version == fee.fixed_version)
    }

    /// Typed by a person as charged of the fixed fee in force. What was typed for an earlier one says nothing of it.
    pub fn charged_before(&self, today: Date) -> i64 {
        let own = self.charged_before_version == self.agreed(today).fixed_version;
        if own { self.charged_before_cents } else { 0 }
    }

    /// What invoices, events and statements charge of the fixed fee in force.
    pub fn billed_cents(&self, today: Date) -> i64 {
        let own = self.own_instalments(self.agreed(today));
        own.map(|part| part.amount_cents - self.instalment_rest(part)).sum()
    }

    /// Cents of the fixed fee in force that nothing charges yet.
    pub fn left_to_plan(&self, today: Date) -> i64 {
        (self.agreed(today).fixed_cents - self.charged_before(today) - self.billed_cents(today)).max(0)
    }

    /// What is left in the instalments of the fixed fee in force that the form of the plan does not change.
    pub fn kept_cents(&self, today: Date) -> i64 {
        let own = self.own_instalments(self.agreed(today));
        let kept = own.filter(|part| self.hold(part, today) != Hold::Open);
        kept.map(|part| self.instalment_rest(part)).sum()
    }

    /// The open instalments are what is left of the fixed fee. Otherwise none of them is billed, because one could be
    /// too much.
    fn instalments_hold(&self, today: Date) -> bool {
        let fee = self.agreed(today);
        !fee.fixed || self.left_to_plan(today) == self.own_open_cents(fee)
    }

    fn own_open_cents(&self, fee: InForce) -> i64 {
        self.own_instalments(fee).map(|part| self.instalment_rest(part)).sum()
    }

    fn ends(&self, today: Date) -> BTreeMap<i32, Date> {
        fixed_ends(&self.terms, self.day(today))
    }

    /// The open instalments that fell due after their fixed fee had ended.
    fn replaced_cents(&self, today: Date) -> i64 {
        let ends = self.ends(today);
        let replaced = |part: &&Instalment| ends.get(&part.version).is_some_and(|end| part.due_on >= *end);
        let open = self.open_instalments().filter(|part| !self.is_invoiced(part.source()));
        open.filter(replaced).map(|part| self.instalment_rest(part)).sum()
    }

    pub(super) fn due_instalments(&self, today: Date) -> Vec<Due> {
        if self.unanswered(today).is_some() {
            return Vec::new();
        }
        let (ends, holds) = (self.ends(today), self.instalments_hold(today));
        let near = |part: &&Instalment| (part.due_on - today).get_days() as i64 <= DAYS_BEFORE_DUE;
        // What an earlier fee left owed does not wait for the plan of the new one.
        let owed = |part: &&Instalment| ends.get(&part.version).map_or(holds, |end| part.due_on < *end);
        let open = self.open_instalments().filter(|part| !self.is_invoiced(part.source()));
        open.filter(near)
            .filter(owed)
            .map(|part| Due {
                client_id: part.client_id,
                notes: self.claim_notes(part.source()),
                ..self.due_instalment(part)
            })
            .collect()
    }

    pub(super) fn due_instalment(&self, part: &Instalment) -> Due {
        Due {
            due_on: Some(part.due_on),
            ..self.open_due(part.source(), part.amount_cents, &part.description())
        }
    }

    pub(super) fn missing_instalments(&self, today: Date) -> Vec<(&'static str, i64)> {
        let mut missing = Vec::new();
        if !self.instalments_hold(today) {
            let planned = self.own_open_cents(self.agreed(today)) > 0;
            let code = if planned { "cobranca_diferente" } else { "sem_cobranca" };
            missing.push((code, self.left_to_plan(today)));
        }
        let replaced = self.replaced_cents(today);
        if replaced > 0 {
            missing.push(("parcelas_substituidas", replaced));
        }
        missing
    }
}
