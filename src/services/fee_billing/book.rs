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
    /// When somebody last saved the plan, and the newest version of the agreement then.
    pub planned_on: Option<Date>,
    pub planned_version: i32,
    pub first_month: Option<Month>,
    pub last_month: Option<Month>,
    /// First and last month of each pause; one without an end lasts until somebody ends it.
    pub pauses: Vec<(Month, Option<Month>)>,
    /// By due date.
    pub instalments: Vec<Instalment>,
    /// Instalments that nobody owes any more. They count as done in their fee.
    pub given_up: Vec<Instalment>,
    /// The part of a fixed fee that was charged outside of the instalments, as typed by a person, by the
    /// [`FixedFee::version`](super::fixed::FixedFee::version) of that time.
    pub charged_before: BTreeMap<i32, i64>,
    /// On a draft or an issued invoice, with the cents of the invoice.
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

    /// The client of the case and whoever agreed one of its fees. An agreement can lack the client that its
    /// instalments have.
    pub fn clients(&self) -> Vec<i64> {
        let agreed = self.terms.iter().filter_map(|terms| terms.client_id);
        let planned = self.instalments.iter().filter_map(|part| part.client_id);
        let clients: BTreeSet<i64> = agreed.chain(planned).chain(self.client_id).collect();
        clients.into_iter().collect()
    }

    pub(super) fn newest_version(&self) -> i32 {
        self.terms.iter().map(|terms| terms.version).max().unwrap_or(0)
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

    /// The cents that an invoice charges of this month or instalment; `None` when no invoice has it.
    fn invoiced_cents(&self, source: Source) -> Option<i64> {
        match source {
            Source::Month(month) => self.billed_months.get(&month).copied(),
            Source::Instalment(id) => self.billed_instalments.get(&id).copied(),
        }
    }

    pub(super) fn is_invoiced(&self, source: Source) -> bool {
        self.invoiced_cents(source).is_some()
    }

    /// What nothing charges of this price. A rest comes back when the event or the statement that had charged it goes
    /// away, or when the parties agree a higher price for a month that is billed.
    pub(super) fn rest_cents(&self, source: Source, price_cents: i64) -> i64 {
        (price_cents - self.invoiced_cents(source).unwrap_or(0) - self.charged_cents(source)).max(0)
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

    fn month_rest(&self, month: Month) -> i64 {
        let price = monthly_fee(&self.terms, month).map_or(0, |fee| fee.monthly_cents);
        self.rest_cents(Source::Month(month), price)
    }

    /// The months of which nothing is left to charge.
    pub fn charged_months(&self) -> BTreeSet<Month> {
        let named = self.claims.iter().filter_map(|claim| match claim.target? {
            EventTarget::Fee(Source::Month(month)) => Some(month),
            _ => None,
        });
        let months = self.billed_months.keys().copied().chain(named);
        months.filter(|month| self.month_rest(*month) == 0).collect()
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
            notes: self.month_notes(month),
            ..self.due_month(month, fee)
        })
        .collect()
    }

    fn due_month(&self, month: Month, fee: InForce) -> Due {
        Due {
            client_id: fee.monthly_client,
            ..self.open_due(Source::Month(month), fee.monthly_cents, &month_description(month))
        }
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
        let mut months = self.open_months(self.first_month.or(self.agreed_month()), Month::of(today).next());
        // Something that charged a part of a billed month went away.
        let undone = self.billed_months.keys().filter(|month| self.month_rest(**month) > 0);
        months.extend(undone.filter_map(|month| monthly_fee(&self.terms, *month).map(|fee| (*month, fee))));
        months.sort_unstable_by_key(|(month, _)| *month);
        let mut sources: Vec<Due> = months
            .into_iter()
            .map(|(month, fee)| self.due_month(month, fee))
            .collect();
        sources.extend(self.open_parts(today));
        sources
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
        let undone = self.undone_cents(today);
        if undone > 0 {
            missing.push(("abatimento_desfeito", undone));
        }
        match self.unanswered(today) {
            Some(terms) => missing.push(("sem_resposta", terms.amount_cents)),
            None => missing.extend(self.missing_instalments(today)),
        }
        missing
    }

    /// What is left of billed months and instalments, and nothing charges.
    fn undone_cents(&self, today: Date) -> i64 {
        let months: i64 = self.billed_months.keys().map(|month| self.month_rest(*month)).sum();
        let fixed = self.fixed(today);
        let parts: i64 = fixed.all().iter().map(|fee| fixed.undone_cents(fee)).sum();
        months + parts
    }

    /// Nobody planned the months, or a month outside of the plan has a price that was agreed or began after somebody
    /// saved the plan. What that person knew and left out is not owed.
    fn missing_months(&self, today: Date) -> Option<(&'static str, i64)> {
        let now = Month::of(today).max(self.agreed_month()?);
        let Some(first) = self.first_month else {
            let (_, fee) = self.open_months(self.agreed_month(), now).pop()?;
            return Some(("sem_cobranca", fee.monthly_cents));
        };
        let last = self.last_month.unwrap_or(now);
        let outside = Month::until(self.agreed_month(), now).filter(|month| *month < first || *month > last);
        let owed = outside.filter(|month| self.is_worked(*month) && !self.is_paused(*month));
        let owed = owed.filter(|month| !self.is_invoiced(Source::Month(*month)) && self.month_rest(*month) > 0);
        let fees = owed.filter_map(|month| monthly_fee(&self.terms, month));
        let newer = fees.filter(|fee| !self.was_known(fee.monthly_version)).last()?;
        Some(("fora_do_periodo", newer.monthly_cents))
    }

    /// Agreed and in force when somebody last saved the plan.
    pub(super) fn was_known(&self, version: i32) -> bool {
        let own = self.terms.iter().find(|terms| terms.version == version);
        let begun = own.is_some_and(|own| self.planned_on.is_some_and(|day| own.effective_on <= self.day(day)));
        begun && version <= self.planned_version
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
mod histories;
#[cfg(test)]
mod tests;
