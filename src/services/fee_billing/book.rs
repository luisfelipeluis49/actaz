//! What a case's agreed fee still has to bill, worked out from its terms, its plan and what was already charged.
//! No query and no clock: the callers bring both.
use std::collections::{BTreeMap, BTreeSet};

use laravel::time::civil::Date;

use super::claims::{Claim, EventTarget};
use super::instalments::Instalment;
use super::month::Month;
use super::terms::{FIXED, InForce, MONTHLY, Terms, in_force, monthly_fee, unanswered};

/// Everything that decides what a case can bill of its agreed fee.
#[derive(Debug, Default, Clone)]
pub struct FeeBook {
    /// The client of the case now.
    pub client_id: Option<i64>,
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
    /// The part of a fixed fee that was charged outside of the instalments, as typed by a person, and the
    /// [`InForce::fixed_version`] of that fee.
    pub charged_before_cents: i64,
    pub charged_before_version: i32,
    /// On a draft or an issued invoice, each with the cents that the invoice left out because something else had
    /// charged them.
    pub billed_months: BTreeMap<Month, i64>,
    pub billed_instalments: BTreeMap<i64, i64>,
    /// Charged outside of the invoices.
    pub claims: Vec<Claim>,
    /// The case is closed, and the month in which it was, when somebody wrote the day down.
    pub closed: bool,
    pub closed_in: Option<Month>,
    /// When it was closed before, if known, and opened again.
    pub reopened: Vec<(Option<Month>, Month)>,
}

/// A month or an instalment that can go on an invoice now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Due {
    pub source: Source,
    /// What is left of the price.
    pub amount_cents: i64,
    /// What something else already charged of it.
    pub subtracted_cents: i64,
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
    /// Today, or the day on which the first fee begins.
    pub(super) fn day(&self, today: Date) -> Date {
        let begins = self.terms.iter().map(|terms| terms.effective_on).min();
        begins.map_or(today, |begins| begins.max(today))
    }

    /// The fee in force today, or the first one when none has begun.
    pub fn agreed(&self, today: Date) -> InForce {
        in_force(&self.terms, self.day(today))
    }

    /// The client of the case and whoever agreed one of its fees.
    pub fn clients(&self) -> Vec<i64> {
        let agreed = self.terms.iter().filter_map(|terms| terms.client_id);
        let clients: BTreeSet<i64> = agreed.chain(self.client_id).collect();
        clients.into_iter().collect()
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

    /// The cents that an invoice of this month or instalment left out; `None` when no invoice has it.
    fn left_out(&self, source: Source) -> Option<i64> {
        match source {
            Source::Month(month) => self.billed_months.get(&month).copied(),
            Source::Instalment(id) => self.billed_instalments.get(&id).copied(),
        }
    }

    pub(super) fn is_invoiced(&self, source: Source) -> bool {
        self.left_out(source).is_some()
    }

    /// What nothing charges of this price. An invoice charges all but what it left out, so a rest comes back when the
    /// event or the statement that had charged it goes away.
    pub(super) fn rest_cents(&self, source: Source, price_cents: i64) -> i64 {
        (self.left_out(source).unwrap_or(price_cents) - self.charged_cents(source)).max(0)
    }

    /// A month or instalment with what is left of its price.
    pub(super) fn open_due(&self, source: Source, price_cents: i64, description: &str) -> Due {
        let amount_cents = self.rest_cents(source, price_cents);
        let part = if amount_cents < price_cents {
            " (valor restante)"
        } else {
            ""
        };
        Due {
            source,
            amount_cents,
            subtracted_cents: price_cents - amount_cents,
            description: format!("{description}{part}"),
            due_on: None,
            client_id: None,
            notes: Vec::new(),
        }
    }

    /// The months from `first` until `last` that have a price, are on no invoice and in no pause, and are not charged
    /// whole by something else.
    fn open_months(&self, first: Option<Month>, last: Month) -> Vec<(Month, InForce)> {
        let last = self.last_month.map_or(last, |end| end.min(last));
        Month::until(first, last)
            .filter(|month| self.is_worked(*month) && !self.is_paused(*month))
            .filter(|month| !self.is_invoiced(Source::Month(*month)))
            .filter_map(|month| monthly_fee(&self.terms, month).map(|fee| (month, fee)))
            .filter(|(month, fee)| self.rest_cents(Source::Month(*month), fee.monthly_cents) > 0)
            .collect()
    }

    /// The months of which nothing is left to charge.
    pub fn charged_months(&self) -> BTreeSet<Month> {
        let named = self.claims.iter().filter_map(|claim| match claim.target? {
            EventTarget::Fee(Source::Month(month)) => Some(month),
            _ => None,
        });
        let price = |month| monthly_fee(&self.terms, month).map_or(0, |fee| fee.monthly_cents);
        let months = self.billed_months.keys().copied().chain(named);
        months
            .filter(|month| self.rest_cents(Source::Month(*month), price(*month)) == 0)
            .collect()
    }

    pub fn due(&self, today: Date) -> Vec<Due> {
        let mut due = self.due_months(today);
        due.extend(self.due_instalments(today));
        due
    }

    fn due_months(&self, today: Date) -> Vec<Due> {
        if self.first_month.is_none() {
            return Vec::new();
        }
        let open = self.open_months(self.first_month, Month::of(today)).into_iter();
        open.map(|(month, fee)| Due {
            client_id: fee.monthly_client,
            notes: self.month_notes(month),
            ..self.open_due(Source::Month(month), fee.monthly_cents, &month_description(month))
        })
        .collect()
    }

    fn month_notes(&self, month: Month) -> Vec<String> {
        let mut notes = self.claim_notes(Source::Month(month));
        if self.closed && self.closed_in.is_none() {
            notes.push("O processo está encerrado, mas sem a data. Confira se este mês ainda é devido.".to_owned());
        }
        notes.extend(self.reopened.iter().find_map(|closing| closed_note(*closing, month)));
        notes
    }

    /// What an amount charged elsewhere can stand for: the instalments and the months until the next one of which
    /// something is left. Before there is a plan, the months count from the agreement.
    pub fn open_sources(&self, today: Date) -> Vec<Due> {
        let months = self.open_months(self.first_month.or(self.agreed_month()), Month::of(today).next());
        let months = months.into_iter().map(|(month, fee)| (month, fee.monthly_cents));
        // An invoice left a part out, and what had charged that part went away.
        let left = self.billed_months.iter().map(|(month, left_out)| (*month, *left_out));
        let left = left.filter(|(month, cents)| self.rest_cents(Source::Month(*month), *cents) > 0);
        let mut months: Vec<_> = months.chain(left).collect();
        months.sort_unstable();
        let months = months
            .into_iter()
            .map(|(month, price)| self.open_due(Source::Month(month), price, &month_description(month)));
        let parts = self.open_instalments().map(|part| self.due_instalment(part));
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
        let undone = self.undone_cents();
        if undone > 0 {
            missing.push(("abatimento_desfeito", undone));
        }
        match self.unanswered(today) {
            Some(terms) => missing.push(("sem_resposta", terms.amount_cents)),
            None => missing.extend(self.missing_instalments(today)),
        }
        missing
    }

    /// What invoices left out, and nothing charges any more.
    fn undone_cents(&self) -> i64 {
        let months = self.billed_months.keys().map(|month| Source::Month(*month));
        let parts = self.billed_instalments.keys().map(|id| Source::Instalment(*id));
        months.chain(parts).map(|source| self.rest_cents(source, 0)).sum()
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

/// For a month between a closing of the case and its reopening. The two months themselves had work.
fn closed_note((closed, reopened): (Option<Month>, Month), month: Month) -> Option<String> {
    if month >= reopened || closed.is_some_and(|closed| month <= closed) {
        return None;
    }
    let Some(closed) = closed else {
        return Some(format!(
            "O processo foi reaberto em {}, e ninguém informou quando ele tinha sido encerrado. \
             Confira se este mês é devido.",
            reopened.label()
        ));
    };
    Some(format!(
        "O processo ficou encerrado de {} a {}. Marque este mês só se houve trabalho nele. \
         Para tirar esses meses da fila, registre uma pausa na cobrança.",
        closed.next().label(),
        reopened.previous().label()
    ))
}

#[cfg(test)]
mod tests;
