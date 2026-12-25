//! What a case's agreed fee still has to bill, worked out from its terms, its plan and what was already charged.
//! No query and no clock: the callers bring both.
use std::collections::BTreeSet;

use laravel::time::civil::Date;

pub const MONTHLY: &str = "contratual_mensal";
pub const FIXED: &str = "contratual_fixo";

/// An instalment can be billed this many days before it is due, so the client has time to pay.
const DAYS_BEFORE_DUE: i64 = 30;

/// A calendar month.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Month(i32);

impl Month {
    pub fn of(day: Date) -> Self {
        Self(i32::from(day.year()) * 12 + i32::from(day.month()) - 1)
    }

    /// Reads `yyyy-mm`, or the month of a `yyyy-mm-dd`.
    pub fn parse(text: &str) -> Option<Self> {
        let month = text.get(..7).filter(|_| matches!(text.len(), 7 | 10))?;
        let day = format!("{month}-01").parse::<Date>().ok()?;
        (2000..=2100).contains(&day.year()).then(|| Self::of(day))
    }

    fn day(self, day: i8) -> Date {
        laravel::time::civil::date((self.0 / 12) as i16, (self.0 % 12) as i8 + 1, day)
    }

    pub fn first_day(self) -> Date {
        self.day(1)
    }

    fn last_day(self) -> Date {
        self.first_day().last_of_month()
    }

    fn next(self) -> Self {
        Self(self.0 + 1)
    }

    /// `2027-03`.
    pub fn code(self) -> String {
        self.first_day().to_string()[..7].to_owned()
    }

    /// `03/2027`.
    pub fn label(self) -> String {
        format!("{:02}/{}", self.0 % 12 + 1, self.0 / 12)
    }
}

/// One version of the fee agreement.
#[derive(Debug, Clone)]
pub struct Terms {
    pub version: i32,
    pub fee_kind: String,
    pub amount_cents: i64,
    pub effective_on: Date,
}

#[derive(Debug, Clone)]
pub struct Instalment {
    pub id: i64,
    pub due_on: Date,
    pub amount_cents: i64,
}

/// Everything that decides what a case can bill of its agreed fee.
#[derive(Debug, Default, Clone)]
pub struct FeeBook {
    /// By version.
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
    /// Months and cents with a receivable of their own, from the fee events of the case.
    pub event_months: BTreeSet<Month>,
    pub event_fixed_cents: i64,
}

/// A month or an instalment that can go on an invoice now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Due {
    pub source: Source,
    pub amount_cents: i64,
    /// What the client reads.
    pub description: String,
    pub due_on: Option<Date>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Month(Month),
    Instalment(i64),
}

impl FeeBook {
    /// The terms in force on a day: the latest version that had begun.
    fn terms_on(&self, day: Date) -> Option<&Terms> {
        self.terms.iter().rev().find(|terms| terms.effective_on <= day)
    }

    /// The terms in force today, or the next ones when none has begun.
    pub fn current(&self, today: Date) -> Option<&Terms> {
        self.terms_on(today)
            .or_else(|| self.terms.iter().min_by_key(|terms| terms.effective_on))
    }

    pub fn is_kind(&self, today: Date, kind: &str) -> bool {
        self.current(today).is_some_and(|terms| terms.fee_kind == kind)
    }

    fn is_paused(&self, month: Month) -> bool {
        let covers = |(from, to): &(Month, Option<Month>)| *from <= month && to.is_none_or(|to| month <= to);
        self.pauses.iter().any(covers)
    }

    /// What the month is worth, billed or not. The terms on its first day decide, or the ones that begin in it when
    /// there were none before: a fee is never divided by days.
    pub fn month_amount(&self, month: Month) -> Option<i64> {
        let planned =
            self.first_month.is_some_and(|first| first <= month) && self.last_month.is_none_or(|l| month <= l);
        if !planned || self.is_paused(month) || self.event_months.contains(&month) {
            return None;
        }
        self.terms_on(month.first_day())
            .or_else(|| self.terms_on(month.last_day()))
            .filter(|terms| terms.fee_kind == MONTHLY)
            .map(|terms| terms.amount_cents)
    }

    /// Cents of the fixed fee in force that no invoice and no receivable charges yet.
    pub fn left_to_plan(&self, today: Date) -> i64 {
        let fee = self.current(today).map_or(0, |terms| terms.amount_cents);
        let billed = self.instalments.iter().filter(|part| self.is_billed(part));
        let billed: i64 = billed.map(|part| part.amount_cents).sum();
        (fee - self.charged_outside() - billed).max(0)
    }

    pub fn is_billed(&self, part: &Instalment) -> bool {
        self.billed_instalments.contains(&part.id)
    }

    /// Cents of the instalments that are on no invoice.
    pub fn open_cents(&self) -> i64 {
        let open = self.instalments.iter().filter(|part| !self.is_billed(part));
        open.map(|part| part.amount_cents).sum()
    }

    /// Cents of the fixed fee that no instalment charges.
    pub fn charged_outside(&self) -> i64 {
        self.charged_before_cents + self.event_fixed_cents
    }

    /// The open instalments are what is left of the fee, or belong to an earlier fixed fee. Otherwise none of them is
    /// billed, because one could be too much.
    fn instalments_hold(&self, today: Date) -> bool {
        !self.is_kind(today, FIXED) || self.left_to_plan(today) == self.open_cents()
    }

    pub fn due(&self, today: Date) -> Vec<Due> {
        let mut due = self.due_months(today);
        if self.instalments_hold(today) {
            due.extend(self.due_instalments(today));
        }
        due
    }

    fn due_months(&self, today: Date) -> Vec<Due> {
        let Some(first) = self.first_month else {
            return Vec::new();
        };
        std::iter::successors(Some(first), |month| Some(month.next()))
            .take_while(|month| *month <= Month::of(today))
            .filter(|month| !self.billed_months.contains(month))
            .filter_map(|month| {
                self.month_amount(month).map(|amount_cents| Due {
                    source: Source::Month(month),
                    amount_cents,
                    description: format!("Honorários mensais — {}", month.label()),
                    due_on: None,
                })
            })
            .collect()
    }

    fn due_instalments(&self, today: Date) -> Vec<Due> {
        let count = self.instalments.len();
        let near = |part: &Instalment| (part.due_on - today).get_days() as i64 <= DAYS_BEFORE_DUE;
        self.instalments
            .iter()
            .enumerate()
            .filter(|(_, part)| near(part) && !self.is_billed(part))
            .map(|(index, part)| Due {
                source: Source::Instalment(part.id),
                amount_cents: part.amount_cents,
                description: match count {
                    1 => "Honorários contratuais".to_owned(),
                    _ => format!("Honorários contratuais — parcela {} de {count}", index + 1),
                },
                due_on: Some(part.due_on),
            })
            .collect()
    }

    /// Why the fee in force cannot be billed yet: nobody said how, or the instalments do not add up to it.
    pub fn missing(&self, today: Date) -> Option<&'static str> {
        if self.is_kind(today, MONTHLY) {
            return self.first_month.is_none().then_some("sem_cobranca");
        }
        if self.instalments_hold(today) {
            return None;
        }
        let planned = self.open_cents() > 0;
        Some(if planned { "cobranca_diferente" } else { "sem_cobranca" })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> Date {
        text.parse().expect("day")
    }

    fn month(text: &str) -> Month {
        Month::parse(text).expect("month")
    }

    fn terms(version: i32, kind: &str, amount_cents: i64, from: &str) -> Terms {
        Terms {
            version,
            fee_kind: kind.to_owned(),
            amount_cents,
            effective_on: day(from),
        }
    }

    fn monthly(from: &str) -> FeeBook {
        FeeBook {
            terms: vec![terms(1, MONTHLY, 100_000, from)],
            revision: 1,
            first_month: Some(month(from)),
            ..FeeBook::default()
        }
    }

    fn months_due(book: &FeeBook, today: &str) -> Vec<(String, i64)> {
        let source = |due: &Due| match due.source {
            Source::Month(month) => month.code(),
            Source::Instalment(id) => id.to_string(),
        };
        book.due(day(today))
            .iter()
            .map(|due| (source(due), due.amount_cents))
            .collect()
    }

    fn months(pairs: &[(&str, i64)]) -> Vec<(String, i64)> {
        pairs.iter().map(|(code, cents)| ((*code).to_owned(), *cents)).collect()
    }

    #[test]
    fn a_month_is_read_and_written() {
        assert_eq!(month("2027-03").label(), "03/2027");
        assert_eq!(month("2027-12-31").code(), "2027-12");
        assert_eq!(month("2027-12").next().code(), "2028-01");
        for wrong in ["2027-13", "2027-3", "1999-01", "2101-01", "março", ""] {
            assert_eq!(Month::parse(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn a_monthly_fee_is_due_once_for_each_month_until_now() {
        let mut book = monthly("2026-12-15");
        let all = months(&[("2026-12", 100_000), ("2027-01", 100_000), ("2027-02", 100_000)]);
        assert_eq!(months_due(&book, "2027-02-01"), all);
        book.billed_months.insert(month("2026-12"));
        book.event_months.insert(month("2027-02"));
        assert_eq!(months_due(&book, "2027-02-28"), all[1..2]);
    }

    #[test]
    fn a_monthly_fee_stops_at_its_end_and_rests_in_a_pause() {
        let mut book = monthly("2027-01-01");
        book.last_month = Some(month("2027-05"));
        book.pauses = vec![(month("2027-02"), Some(month("2027-03")))];
        let codes = |book: &FeeBook| {
            months_due(book, "2027-09-10")
                .into_iter()
                .map(|due| due.0)
                .collect::<Vec<_>>()
        };
        assert_eq!(codes(&book), ["2027-01", "2027-04", "2027-05"]);
        book.pauses = vec![(month("2027-02"), None)];
        assert_eq!(codes(&book), ["2027-01"], "a pause without an end");
    }

    #[test]
    fn new_terms_count_from_the_first_whole_month() {
        let mut book = monthly("2027-01-01");
        book.terms.push(terms(2, MONTHLY, 150_000, "2027-02-10"));
        book.terms.push(terms(3, "hora", 0, "2027-04-01"));
        let due = months(&[("2027-01", 100_000), ("2027-02", 100_000), ("2027-03", 150_000)]);
        assert_eq!(months_due(&book, "2027-05-01"), due);
    }

    fn fixed(parts: &[(i64, &str, i64)]) -> FeeBook {
        let part = |&(id, due_on, amount_cents): &(i64, &str, i64)| Instalment {
            id,
            due_on: day(due_on),
            amount_cents,
        };
        FeeBook {
            terms: vec![terms(1, FIXED, 90_000, "2027-01-01")],
            instalments: parts.iter().map(part).collect(),
            ..FeeBook::default()
        }
    }

    #[test]
    fn an_instalment_is_due_a_month_before_its_day() {
        let mut book = fixed(&[(7, "2027-02-10", 60_000), (8, "2027-04-10", 30_000)]);
        assert_eq!(months_due(&book, "2027-01-10"), []);
        assert_eq!(months_due(&book, "2027-01-11"), months(&[("7", 60_000)]));
        assert_eq!(
            book.due(day("2027-01-11"))[0].description,
            "Honorários contratuais — parcela 1 de 2"
        );
        book.billed_instalments.insert(7);
        assert_eq!(months_due(&book, "2027-04-10"), months(&[("8", 30_000)]));
        assert_eq!(book.missing(day("2027-04-10")), None);
    }

    #[test]
    fn a_fixed_fee_is_never_billed_above_what_was_agreed() {
        let today = day("2027-02-01");
        let mut book = fixed(&[(7, "2027-02-10", 90_000)]);
        assert_eq!(book.due(today).len(), 1);
        book.event_fixed_cents = 10_000;
        assert_eq!(
            (book.due(today).len(), book.missing(today)),
            (0, Some("cobranca_diferente"))
        );
        book.instalments[0].amount_cents = 50_000;
        book.charged_before_cents = 30_000;
        assert_eq!((book.due(today).len(), book.missing(today)), (1, None));
        assert_eq!(fixed(&[]).missing(today), Some("sem_cobranca"));
        // A lower fee was agreed after more than it had been billed: there is nothing left to plan.
        book.billed_instalments.insert(7);
        book.terms[0].amount_cents = 10_000;
        assert_eq!((book.left_to_plan(today), book.missing(today)), (0, None));
    }

    #[test]
    fn a_fee_without_a_plan_says_so() {
        let mut book = monthly("2027-01-01");
        book.first_month = None;
        assert_eq!(
            (book.due(day("2027-02-01")).len(), book.missing(day("2027-02-01"))),
            (0, Some("sem_cobranca"))
        );
        book.terms = vec![terms(1, "hora", 0, "2027-01-01")];
        assert_eq!(book.missing(day("2027-02-01")), None);
    }
}
