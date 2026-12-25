//! What a case's agreed fee still has to bill, worked out from its terms, its plan and what was already charged.
//! No query and no clock: the callers bring both.
use std::collections::BTreeSet;

use laravel::time::civil::Date;

use super::claims::{EventClaim, EventTarget};
use super::month::Month;
use super::terms::{FIXED, InForce, MONTHLY, Terms, in_force, monthly_fee, unanswered};

/// An instalment can be billed this many days before it is due, so the client has time to pay.
const DAYS_BEFORE_DUE: i64 = 30;

#[derive(Debug, Clone)]
pub struct Instalment {
    pub id: i64,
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
}

/// Everything that decides what a case can bill of its agreed fee.
#[derive(Debug, Default, Clone)]
pub struct FeeBook {
    /// By version, without the success fees.
    pub terms: Vec<Terms>,
    /// 0 while nobody has said how to bill.
    pub revision: i32,
    pub first_month: Option<Month>,
    pub last_month: Option<Month>,
    /// First and last month of each pause; one without an end lasts until somebody ends it.
    pub pauses: Vec<(Month, Option<Month>)>,
    /// By due date.
    pub instalments: Vec<Instalment>,
    /// The part of the fixed fee that was charged outside of the instalments, as typed by a person.
    pub charged_before_cents: i64,
    /// On a draft or an issued invoice.
    pub billed_months: BTreeSet<Month>,
    pub billed_instalments: BTreeSet<i64>,
    /// Fee events with a receivable of their own.
    pub events: Vec<EventClaim>,
    /// The case is closed, and the month in which it was, when somebody wrote the day down.
    pub closed: bool,
    pub closed_in: Option<Month>,
}

/// A month or an instalment that can go on an invoice now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Due {
    pub source: Source,
    pub amount_cents: i64,
    /// What the client reads.
    pub description: String,
    pub due_on: Option<Date>,
    /// Who agreed the fee; `None` for the client of the case.
    pub client_id: Option<i64>,
    /// Why a person must look before billing it. Only the firm reads this.
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    Month(Month),
    Instalment(i64),
}

impl FeeBook {
    /// The fee in force today, or the first one when none has begun.
    pub fn agreed(&self, today: Date) -> InForce {
        let begins = self.terms.iter().map(|terms| terms.effective_on).min();
        in_force(&self.terms, begins.map_or(today, |begins| begins.max(today)))
    }

    pub fn bills_months(&self) -> bool {
        self.terms.iter().any(|terms| terms.fee_kind == MONTHLY)
    }

    pub fn bills_instalments(&self) -> bool {
        self.terms.iter().any(|terms| terms.fee_kind == FIXED)
    }

    pub fn covers_hours(&self, day: Date) -> bool {
        in_force(&self.terms, day).covers_hours()
    }

    /// The month in which the first agreement begins.
    pub fn agreed_month(&self) -> Option<Month> {
        self.terms.iter().map(|terms| Month::of(terms.effective_on)).min()
    }

    fn is_paused(&self, month: Month) -> bool {
        let covers = |(from, to): &(Month, Option<Month>)| *from <= month && to.is_none_or(|to| month <= to);
        self.pauses.iter().any(covers)
    }

    /// The case was still open in it. The month of the closing is the last one.
    fn is_worked(&self, month: Month) -> bool {
        self.closed_in.is_none_or(|closed| month <= closed)
    }

    /// The months from `first` until `last` that have a price and are on no invoice and in no pause. An event that
    /// covers the whole price takes its month out.
    fn open_months(&self, first: Option<Month>, last: Month) -> Vec<(Month, InForce)> {
        let last = self.last_month.map_or(last, |end| end.min(last));
        Month::until(first, last)
            .filter(|month| self.is_worked(*month) && !self.is_paused(*month) && !self.billed_months.contains(month))
            .filter_map(|month| monthly_fee(&self.terms, month).map(|fee| (month, fee)))
            .filter(|(month, fee)| !self.is_taken(Source::Month(*month), fee.monthly_cents))
            .collect()
    }

    /// On an invoice, or charged by an event.
    pub fn is_billed(&self, part: &Instalment) -> bool {
        self.billed_instalments.contains(&part.id) || self.is_taken(Source::Instalment(part.id), part.amount_cents)
    }

    /// What invoices and events charge of the fixed fee in force.
    pub fn billed_cents(&self, today: Date) -> i64 {
        let since = self.agreed(today).fixed_since;
        let own = |part: &&Instalment| since.is_none_or(|since| part.due_on >= since) && self.is_billed(part);
        self.instalments.iter().filter(own).map(|part| part.amount_cents).sum()
    }

    /// Cents of the fixed fee in force that nothing charges yet.
    pub fn left_to_plan(&self, today: Date) -> i64 {
        (self.agreed(today).fixed_cents - self.charged_before_cents - self.billed_cents(today)).max(0)
    }

    /// The months that invoices and events charge.
    pub fn charged_months(&self) -> BTreeSet<Month> {
        let named = self.events.iter().filter_map(|event| match event.target? {
            EventTarget::Fee(Source::Month(month)) => Some(month),
            _ => None,
        });
        let price = |month| monthly_fee(&self.terms, month).map_or(0, |fee| fee.monthly_cents);
        let taken = named.filter(|month| self.is_taken(Source::Month(*month), price(*month)));
        self.billed_months.iter().copied().chain(taken).collect()
    }

    pub fn open_instalments(&self) -> impl Iterator<Item = &Instalment> {
        self.instalments.iter().filter(|part| !self.is_billed(part))
    }

    pub fn open_cents(&self) -> i64 {
        self.open_instalments().map(|part| part.amount_cents).sum()
    }

    /// The open instalments that fell due after another kind of fee took the place of theirs.
    fn replaced_cents(&self, today: Date) -> i64 {
        let ended = self.agreed(today).fixed_ended_on;
        let replaced = self
            .open_instalments()
            .filter(|part| ended.is_some_and(|ended| part.due_on >= ended));
        replaced.map(|part| part.amount_cents).sum()
    }

    /// The open instalments are what is left of the fixed fee. Otherwise none of them is billed, because one could be
    /// too much.
    fn instalments_hold(&self, today: Date) -> bool {
        !self.agreed(today).fixed || self.left_to_plan(today) == self.open_cents()
    }

    pub fn due(&self, today: Date) -> Vec<Due> {
        let mut due = self.due_months(today);
        if self.instalments_hold(today) && self.unanswered(today).is_none() {
            due.extend(self.due_instalments(today));
        }
        due
    }

    fn due_months(&self, today: Date) -> Vec<Due> {
        if self.first_month.is_none() {
            return Vec::new();
        }
        let open = self.open_months(self.first_month, Month::of(today)).into_iter();
        open.map(|(month, fee)| Due {
            source: Source::Month(month),
            amount_cents: fee.monthly_cents,
            description: month_description(month),
            due_on: None,
            client_id: fee.monthly_client,
            notes: self.month_notes(month),
        })
        .collect()
    }

    fn month_notes(&self, month: Month) -> Vec<String> {
        let mut notes = self.event_notes(Source::Month(month));
        if self.closed && self.closed_in.is_none() {
            notes.push("O processo está encerrado, mas sem a data. Confira se este mês ainda é devido.".to_owned());
        }
        notes
    }

    fn due_instalments(&self, today: Date) -> Vec<Due> {
        let fee = self.agreed(today);
        let near = |part: &&Instalment| (part.due_on - today).get_days() as i64 <= DAYS_BEFORE_DUE;
        let held = |part: &&Instalment| fee.fixed_ended_on.is_none_or(|ended| part.due_on < ended);
        let due = self.open_instalments().filter(near).filter(held);
        due.map(|part| Due {
            source: Source::Instalment(part.id),
            amount_cents: part.amount_cents,
            description: part.description(),
            due_on: Some(part.due_on),
            client_id: fee.fixed_client,
            notes: self.event_notes(Source::Instalment(part.id)),
        })
        .collect()
    }

    /// What a fee event can stand for: the instalments and the months until the next one that nothing charges yet.
    /// Before there is a plan, the months count from the agreement.
    pub fn open_sources(&self, today: Date) -> Vec<Due> {
        let source = |source, amount_cents, description, due_on| Due {
            source,
            amount_cents,
            description,
            due_on,
            client_id: None,
            notes: Vec::new(),
        };
        let months = self.open_months(self.first_month.or(self.agreed_month()), Month::of(today).next());
        let months = months
            .into_iter()
            .map(|(month, fee)| source(Source::Month(month), fee.monthly_cents, month_description(month), None));
        let parts = self.open_instalments().map(|part| {
            let id = Source::Instalment(part.id);
            source(id, part.amount_cents, part.description(), Some(part.due_on))
        });
        months.chain(parts).collect()
    }

    /// Gives back what one invoice holds, to see whether it could be billed again just as it is.
    pub fn release(&mut self, sources: &[Source]) {
        for source in sources {
            match source {
                Source::Month(month) => self.billed_months.remove(month),
                Source::Instalment(id) => self.billed_instalments.remove(id),
            };
        }
    }

    /// See [`unanswered`].
    pub fn unanswered(&self, today: Date) -> Option<&Terms> {
        unanswered(&self.terms, today)
    }

    /// Why a part of the agreed fee cannot be billed yet, with the cents of it.
    pub fn missing(&self, today: Date) -> Vec<(&'static str, i64)> {
        let mut missing: Vec<_> = self.missing_months(today).into_iter().collect();
        if let Some(terms) = self.unanswered(today) {
            missing.push(("sem_resposta", terms.amount_cents));
            return missing;
        }
        if !self.instalments_hold(today) {
            let planned = self.open_cents() > 0;
            let code = if planned { "cobranca_diferente" } else { "sem_cobranca" };
            missing.push((code, self.left_to_plan(today)));
        }
        let replaced = self.replaced_cents(today);
        if replaced > 0 {
            missing.push(("parcelas_substituidas", replaced));
        }
        missing
    }

    /// Nobody planned the months, or a monthly fee began after the last planned one.
    fn missing_months(&self, today: Date) -> Option<(&'static str, i64)> {
        let now = Month::of(today).max(self.agreed_month()?);
        if self.first_month.is_none() {
            let (_, fee) = self.open_months(self.agreed_month(), now).pop()?;
            return Some(("sem_cobranca", fee.monthly_cents));
        }
        let end = self.last_month?;
        let fee = |month| monthly_fee(&self.terms, month);
        let ended_with = Month::until(self.agreed_month(), end).filter_map(fee).last();
        let later = Month::until(Some(end.next()), now).filter(|month| self.is_worked(*month));
        let newer = later.filter_map(fee).last()?;
        let is_new = ended_with.is_none_or(|old| newer.monthly_version > old.monthly_version);
        is_new.then_some(("fora_do_periodo", newer.monthly_cents))
    }
}

fn month_description(month: Month) -> String {
    format!("Honorários mensais — {}", month.label())
}

#[cfg(test)]
mod tests;
