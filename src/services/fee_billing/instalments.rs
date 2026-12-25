//! The instalments of the fixed fees of a case. Each keeps to its own fee, and no fee charges more than its price.
use laravel::time::civil::Date;

use super::book::{Due, FeeBook, Source};
use super::fixed::{FixedFee, FixedFees, Standing};
use super::terms::Terms;

/// An instalment can be billed this many days before it is due, so the client has time to pay.
const DAYS_BEFORE_DUE: i64 = 30;

#[derive(Debug, Clone)]
pub struct Instalment {
    pub id: i64,
    /// Of which fixed fee it is a part: [`FixedFee::version`] when it was planned.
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

    pub(super) fn source(&self) -> Source {
        Source::Instalment(self.id)
    }
}

/// What a person can do with an instalment in the form of the plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hold {
    /// Plan it again.
    Open,
    /// It belongs to another fee than the one that the form plans. It can only be given up.
    Earlier,
    /// Something charges it, or a part of it.
    Charged,
}

/// The fixed fees of a book on a day, with what each has charged and what is left of it.
pub struct FixedBook<'a> {
    book: &'a FeeBook,
    fees: FixedFees,
    /// See [`FixedBook::planned`].
    planned: Option<i32>,
}

impl FeeBook {
    pub fn fixed(&self, today: Date) -> FixedBook<'_> {
        // An agreement without a client is of whoever its instalments were planned for.
        let planned = |version: i32| {
            let mut parts = self.instalments.iter().chain(&self.given_up);
            parts
                .find(|part| part.version == version)
                .and_then(|part| part.client_id)
        };
        let known = |terms: &Terms| Terms {
            client_id: terms.client_id.or_else(|| planned(terms.version)),
            ..terms.clone()
        };
        let terms: Vec<Terms> = self.terms.iter().map(known).collect();
        let mut fixed = FixedBook {
            book: self,
            fees: FixedFees::on(&terms, self.day(today)),
            planned: None,
        };
        let in_force = || fixed.all().iter().filter(|fee| fee.standing == Standing::InForce);
        let needs_plan = in_force().find(|fee| !fixed.is_planned(fee));
        fixed.planned = needs_plan.or_else(|| in_force().next_back()).map(|fee| fee.version);
        fixed
    }

    /// What nothing charges yet of this instalment.
    pub fn instalment_rest(&self, part: &Instalment) -> i64 {
        self.rest_cents(part.source(), part.amount_cents)
    }

    /// The instalments that the form of the plan replaces.
    pub fn editable_instalments(&self, today: Date) -> impl Iterator<Item = &Instalment> {
        let fixed = self.fixed(today);
        let editable = move |part: &&Instalment| fixed.hold(part) == Hold::Open;
        self.instalments.iter().filter(editable)
    }

    /// See [`FixedBook::left_cents`], for the fee that the form plans.
    pub fn left_to_plan(&self, today: Date) -> i64 {
        let fixed = self.fixed(today);
        fixed.planned().map_or(0, |fee| fixed.left_cents(fee))
    }

    pub(super) fn due_instalments(&self, today: Date) -> Vec<Due> {
        if self.unanswered(today).is_some() {
            return Vec::new();
        }
        let near = |part: &&Instalment| (part.due_on - today).get_days() as i64 <= DAYS_BEFORE_DUE;
        let fixed = self.fixed(today);
        let mut offered: Vec<_> = fixed.all().iter().flat_map(|fee| fixed.offered(fee)).collect();
        offered.sort_by_key(|part| (part.due_on, part.id));
        let due = offered.into_iter().filter(near).map(|part| Due {
            notes: self.claim_notes(part.source()),
            ..self.due_instalment(part)
        });
        due.collect()
    }

    fn due_instalment(&self, part: &Instalment) -> Due {
        Due {
            due_on: Some(part.due_on),
            client_id: part.client_id,
            ..self.open_due(part.source(), part.amount_cents, &part.description())
        }
    }

    /// The instalments that an amount charged elsewhere can stand for, each with what is left of it and of its fee.
    pub(super) fn open_parts(&self, today: Date) -> Vec<Due> {
        let fixed = self.fixed(today);
        let left = |part: &Instalment| {
            let fee = fixed.fee(part).filter(|fee| !fixed.is_replaced(fee, part))?;
            let left = if self.is_invoiced(part.source()) {
                fixed.undone_cents(fee)
            } else {
                fixed.chargeable_cents(fee)
            };
            let due = self.due_instalment(part);
            let amount_cents = due.amount_cents.min(left);
            (amount_cents > 0).then_some(Due { amount_cents, ..due })
        };
        self.instalments.iter().filter_map(left).collect()
    }

    pub(super) fn missing_instalments(&self, today: Date) -> Vec<(&'static str, i64)> {
        let fixed = self.fixed(today);
        fixed.all().iter().flat_map(|fee| fixed.missing(fee)).collect()
    }
}

impl FixedBook<'_> {
    pub fn all(&self) -> &[FixedFee] {
        &self.fees.fees
    }

    pub fn fee(&self, part: &Instalment) -> Option<&FixedFee> {
        self.fees.find(self.fees.version_of(part.version))
    }

    /// The fee that the form plans: the first one in force that still needs it, or the last one in force.
    pub fn planned(&self) -> Option<&FixedFee> {
        self.fees.find(self.planned?)
    }

    pub fn hold(&self, part: &Instalment) -> Hold {
        if self.book.is_invoiced(part.source()) || self.book.charged_cents(part.source()) > 0 {
            return Hold::Charged;
        }
        if self.planned == Some(self.fees.version_of(part.version)) {
            Hold::Open
        } else {
            Hold::Earlier
        }
    }

    fn parts(&self, fee: &FixedFee) -> impl Iterator<Item = &Instalment> {
        let version = fee.version;
        let own = move |part: &&Instalment| self.fees.version_of(part.version) == version;
        self.book.instalments.iter().filter(own)
    }

    /// The instalments of the fee that are on no invoice, and of which something is left.
    fn open(&self, fee: &FixedFee) -> impl Iterator<Item = &Instalment> {
        let open = |part: &&Instalment| !self.book.is_invoiced(part.source()) && self.book.instalment_rest(part) > 0;
        self.parts(fee).filter(open)
    }

    fn rest_of<'p>(&self, parts: impl Iterator<Item = &'p Instalment>) -> i64 {
        parts.map(|part| self.book.instalment_rest(part)).sum()
    }

    /// Typed by a person as charged of this fee without its instalments.
    pub fn charged_before(&self, fee: &FixedFee) -> i64 {
        let typed = self.book.charged_before.iter();
        let own = typed.filter(|(version, _)| self.fees.version_of(**version) == fee.version);
        own.map(|(_, cents)| cents).sum()
    }

    /// The stored versions of what was typed for this fee.
    pub(super) fn typed_versions(&self, fee: &FixedFee) -> Vec<i32> {
        let stored = self.book.charged_before.keys().copied();
        stored
            .filter(|version| self.fees.version_of(*version) == fee.version)
            .collect()
    }

    /// What invoices, events and statements charge of its instalments.
    pub fn billed_cents(&self, fee: &FixedFee) -> i64 {
        let price: i64 = self.parts(fee).map(|part| part.amount_cents).sum();
        price - self.rest_of(self.parts(fee))
    }

    /// What the firm gave up of it. Nobody owes that any more, also after the plan or the price changes.
    pub fn given_up_cents(&self, fee: &FixedFee) -> i64 {
        let own = |part: &&Instalment| self.fees.version_of(part.version) == fee.version;
        self.book
            .given_up
            .iter()
            .filter(own)
            .map(|part| part.amount_cents)
            .sum()
    }

    fn done_cents(&self, fee: &FixedFee) -> i64 {
        self.charged_before(fee) + self.billed_cents(fee) + self.given_up_cents(fee)
    }

    /// Cents of the fee that somebody still owes.
    pub fn left_cents(&self, fee: &FixedFee) -> i64 {
        (fee.total_cents - self.done_cents(fee)).max(0)
    }

    /// A new price of which nothing is left, because all that was charged before counts for it, and nobody saved the
    /// plan since. It may have been meant as a further fee.
    fn is_used_up(&self, fee: &FixedFee) -> bool {
        let done = self.done_cents(fee);
        fee.was_in_force && done > 0 && done >= fee.total_cents && !self.book.was_known(fee.newest_version)
    }

    /// The cents charged above the price, for the page of the case: while the fee is in force, and until somebody
    /// saves the plan with a price that is used up, which can be by zero cents.
    pub fn above_price(&self, fee: &FixedFee) -> Option<i64> {
        let above = (self.done_cents(fee) - fee.total_cents).max(0);
        let shown = above > 0 && fee.standing == Standing::InForce || self.is_used_up(fee);
        shown.then_some(above)
    }

    fn invoiced_rest(&self, fee: &FixedFee) -> i64 {
        self.rest_of(self.parts(fee).filter(|part| self.book.is_invoiced(part.source())))
    }

    /// What invoices left out of its instalments, and nothing charges any more. Of a fee that never was in force
    /// nothing is owed.
    pub(super) fn undone_cents(&self, fee: &FixedFee) -> i64 {
        if !fee.was_in_force {
            return 0;
        }
        self.invoiced_rest(fee).min(self.left_cents(fee))
    }

    fn partly_rest(&self, fee: &FixedFee) -> i64 {
        self.rest_of(self.open(fee).filter(|part| self.book.charged_cents(part.source()) > 0))
    }

    /// What is left in instalments that the form does not change, because a part of them is charged.
    pub fn kept_cents(&self, fee: &FixedFee) -> i64 {
        self.invoiced_rest(fee) + self.partly_rest(fee)
    }

    /// What the instalments of the form must add up to. Below zero when those that it does not change are too much.
    pub(super) fn cents_to_plan(&self, fee: &FixedFee) -> i64 {
        self.chargeable_cents(fee) - self.partly_rest(fee)
    }

    /// What its open instalments may charge at most. After its end, what was given up takes nothing from the
    /// instalments that fell due before: they are not planned again.
    fn chargeable_cents(&self, fee: &FixedFee) -> i64 {
        let left = match fee.standing {
            Standing::Ended(_) => (fee.total_cents - self.charged_before(fee) - self.billed_cents(fee)).max(0),
            _ => self.left_cents(fee),
        };
        left - self.undone_cents(fee)
    }

    /// What a fee that ended left owed without an instalment for it.
    pub fn unplanned_cents(&self, fee: &FixedFee) -> i64 {
        if !fee.was_in_force || !matches!(fee.standing, Standing::Ended(_)) {
            return 0;
        }
        (self.left_cents(fee) - self.undone_cents(fee) - self.rest_of(self.open(fee))).max(0)
    }

    /// The open instalments are what is left of the fee in force.
    pub(super) fn is_planned(&self, fee: &FixedFee) -> bool {
        self.rest_of(self.open(fee)) == self.chargeable_cents(fee)
    }

    /// Open when its fee ended, and due only after that. Of a fee that never was in force nothing is due.
    fn is_replaced(&self, fee: &FixedFee, part: &Instalment) -> bool {
        let after = matches!(fee.standing, Standing::Ended(on) if part.due_on >= on || !fee.was_in_force);
        after && !self.book.is_invoiced(part.source())
    }

    /// The instalments that can be billed, near or not. None, when together they come to another amount than what is
    /// left of the fee, because one could be too much. A fee that ended leaves those that fell due before.
    fn offered(&self, fee: &FixedFee) -> Vec<&Instalment> {
        let offered: Vec<&Instalment> = match fee.standing {
            Standing::InForce if self.is_planned(fee) => self.open(fee).collect(),
            Standing::Ended(_) => self.open(fee).filter(|part| !self.is_replaced(fee, part)).collect(),
            _ => Vec::new(),
        };
        let fits = self.rest_of(offered.iter().copied()) <= self.chargeable_cents(fee);
        if fits { offered } else { Vec::new() }
    }

    /// Why parts of the fee are not billed.
    fn missing(&self, fee: &FixedFee) -> Vec<(&'static str, i64)> {
        let open = self.rest_of(self.open(fee));
        let missing = match fee.standing {
            Standing::InForce if self.is_planned(fee) => vec![],
            Standing::InForce if open > 0 => vec![("cobranca_diferente", self.chargeable_cents(fee))],
            Standing::InForce => vec![("sem_cobranca", self.chargeable_cents(fee))],
            Standing::Ended(_) => {
                let replaced = open - self.rest_of(self.offered(fee).into_iter());
                vec![
                    ("parcelas_substituidas", replaced),
                    ("fixo_sem_cobranca", self.unplanned_cents(fee)),
                ]
            }
            Standing::Waiting => vec![],
        };
        let used_up = self.above_price(fee).filter(|_| self.is_used_up(fee));
        missing
            .into_iter()
            .filter(|(code, cents)| *cents > 0 || *code == "cobranca_diferente")
            .chain(used_up.map(|above| ("fixo_ja_cobrado", above)))
            .collect()
    }
}
