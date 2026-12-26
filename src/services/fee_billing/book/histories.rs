//! Thousands of invented histories of a case, the same ones at every run. After each step the book must keep its
//! promises, whatever happened before and in whatever order. `oracle` says what was agreed; the lines that a history
//! wrote down say what was charged.
use std::collections::BTreeSet;

use laravel::time::ToSpan;

use super::super::claims::ChargedBy;
use super::super::instalments::Hold;
use super::super::replan::{Refusal, Said};
use super::super::standing::{standing, ticked};
use super::super::terms::mixes_clients;
use super::*;

mod checks;
mod oracle;

const HISTORIES: u64 = 3_000;
const STEPS: usize = 25;
const THREADS: usize = 4;

/// SplitMix64.
struct Dice(u64);

impl Dice {
    fn below(&mut self, limit: i64) -> i64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((mixed ^ (mixed >> 31)) % limit.max(1) as u64) as i64
    }

    fn between(&mut self, first: i64, last: i64) -> i64 {
        first + self.below(last - first + 1)
    }

    fn one_in(&mut self, count: i64) -> bool {
        self.below(count) == 0
    }
}

/// An item of an invoice, or an amount charged by an event or a statement.
#[derive(Debug, Clone)]
struct Line {
    source: Option<Source>,
    cents: i64,
    by_invoice: bool,
}

struct History {
    dice: Dice,
    today: Date,
    book: FeeBook,
    lines: Vec<Line>,
    last_id: i64,
    told: Vec<String>,
    fault: Option<String>,
}

impl History {
    fn new(seed: u64) -> Self {
        let mut history = Self {
            dice: Dice(seed),
            today: "2027-01-15".parse().expect("day"),
            book: FeeBook::default(),
            lines: Vec::new(),
            last_id: 0,
            told: Vec::new(),
            fault: None,
        };
        history.book.client_id = Some(1);
        history.agree();
        history
    }

    fn tell(&mut self, step: String) {
        self.told.push(format!("{}: {step}", self.today));
    }

    fn step(&mut self) {
        match self.dice.below(20) {
            0..=1 => self.agree(),
            2 => self.answer(),
            3..=6 => self.plan(),
            7..=9 => self.bill(),
            10..=11 => self.charge_elsewhere(),
            12..=13 => self.take_back(),
            14 => self.close_or_reopen(),
            15 => self.pass_to_another_client(),
            _ => self.wait(),
        }
        self.write_down();
    }

    /// What `load` reads of the invoices, the events and the statements.
    fn write_down(&mut self) {
        let book = &mut self.book;
        (book.billed_months, book.billed_instalments) = Default::default();
        for line in self.lines.iter().filter(|line| line.by_invoice) {
            match line.source.expect("source") {
                Source::Month(month) => book.billed_months.insert(month, line.cents),
                Source::Instalment(id) => book.billed_instalments.insert(id, line.cents),
            };
        }
        let claims = self.lines.iter().filter(|line| !line.by_invoice);
        let claim = |line: &Line| Claim {
            by: ChargedBy::Event,
            on: self.today,
            amount_cents: line.cents,
            target: line.source.map(EventTarget::Fee),
        };
        book.claims = claims.map(claim).collect();
    }

    fn day_near(&mut self, before: i64, after: i64) -> Date {
        let days = self.dice.between(-before, after);
        self.today.checked_add(days.days()).expect("day")
    }

    /// Often on the first day of an older version, as when somebody corrects one.
    fn agree(&mut self) {
        if self.book.terms.len() >= 7 {
            return;
        }
        let kinds = [FIXED, FIXED, FIXED, MONTHLY, MONTHLY, "hora"];
        let fee_kind = kinds[self.dice.below(6) as usize].to_owned();
        let older = self.dice.below(self.book.terms.len() as i64) as usize;
        let near = self.day_near(60, 40);
        let older = self.book.terms.get(older).map(|terms| terms.effective_on);
        let effective_on = older.filter(|_| self.dice.one_in(3)).unwrap_or(near);
        let adds = match self.dice.below(8) {
            0 => None,
            1..=3 => Some(true),
            _ => Some(false),
        };
        let terms = Terms {
            version: self.book.terms.len() as i32 + 1,
            amount_cents: if fee_kind == "hora" {
                0
            } else {
                self.dice.between(1, 12) * 1_000
            },
            fee_kind,
            effective_on,
            replaced: self.ticks(adds, &self.book.terms.clone()),
            adds,
            client_id: self.book.client_id,
        };
        let mut agreed = self.book.terms.clone();
        agreed.push(terms.clone());
        if mixes_clients(&agreed) {
            return self.tell(format!("refused: {terms:?}"));
        }
        self.tell(format!("{terms:?}"));
        self.book.terms = agreed;
    }

    /// Some of the fees that stand, as the form lists them. Older agreements have no list: they replaced everything.
    fn ticks(&mut self, adds: Option<bool>, older: &[Terms]) -> Option<Vec<i32>> {
        let fees = standing(older);
        if adds != Some(false) || fees.len() < 2 || self.dice.one_in(5) {
            return None;
        }
        let sure = self.dice.below(fees.len() as i64) as usize;
        let meant = fees.iter().enumerate();
        let meant = meant.filter(|(index, _)| *index == sure || self.dice.one_in(3));
        let newest: Vec<i32> = meant.map(|(_, fee)| fee.newest()).collect();
        ticked(&fees, &newest)
    }

    fn answer(&mut self) {
        let Some(version) = self.book.unanswered(self.today).map(|terms| terms.version) else {
            return;
        };
        let mut agreed = self.book.terms.clone();
        let (older, later) = agreed.split_at_mut(version as usize - 1);
        later[0].adds = Some(self.dice.one_in(2));
        later[0].replaced = self.ticks(later[0].adds, older);
        let said = format!("version {version}: {:?} {:?}", later[0].adds, later[0].replaced);
        if mixes_clients(&agreed) {
            return self.tell(format!("refused: {said}"));
        }
        self.tell(said);
        self.book.terms = agreed;
    }

    /// Saves the form just as the page fills it, with some of the choices that a person has.
    fn plan(&mut self) {
        self.plan_months();
        let book = self.book.clone();
        let fixed = book.fixed(self.today);
        let earlier = book.instalments.iter().filter(|part| fixed.hold(part) == Hold::Earlier);
        let given_up: Vec<i64> = earlier.map(|part| part.id).filter(|_| self.dice.one_in(4)).collect();
        let rests = fixed.all().iter().filter(|fee| fixed.unplanned_cents(fee) > 0);
        let rests: Vec<i32> = rests.map(|fee| fee.version).filter(|_| self.dice.one_in(3)).collect();
        let (mut typed, mut left) = (0, 0);
        if let Some(fee) = fixed.planned() {
            typed = fixed.charged_before(fee);
            let settled = fixed.billed_cents(fee) + fixed.given_up_cents(fee) + fixed.kept_cents(fee);
            // `leftCents` of the page.
            let rest = |typed: i64| (fee.total_cents - typed - settled).max(0);
            if self.dice.one_in(4) {
                typed = self.dice.between(0, rest(0));
            }
            left = rest(typed);
        }
        let said = Said {
            given_up: &given_up,
            given_up_rests: &rests,
            instalments: &self.divided(left),
            charged_before_cents: typed,
        };
        self.tell(format!("plan {left}, typed {typed}, given up {given_up:?} {rests:?}"));
        self.save(&said);
    }

    fn plan_months(&mut self) {
        let agreed = self.book.agreed_month();
        self.book.planned_on = Some(self.today);
        self.book.planned_version = self.book.newest_version();
        let first = self.book.bills_months().then_some(agreed).flatten();
        self.book.first_month = first.map(|month| if self.dice.one_in(5) { month.next() } else { month });
        self.book.last_month = None;
        self.book.pauses.clear();
        if self.dice.one_in(6) {
            let last = Month::of(self.day_near(60, 60));
            self.book.last_month = first.map(|first| last.max(first.next()));
        }
        if self.dice.one_in(6) {
            let from = Month::of(self.day_near(90, 60));
            self.book.pauses.push((from, self.dice.one_in(2).then(|| from.next())));
        }
        let months = (self.book.first_month, self.book.last_month, &self.book.pauses);
        let months = format!("months {months:?}");
        self.tell(months);
    }

    fn divided(&mut self, total: i64) -> Vec<(Date, i64)> {
        let count = self.dice.between(1, 6).min(total);
        let first = self.day_near(60, 40);
        let each = |index: i64| {
            let cents = total / count + if index == 0 { total % count } else { 0 };
            (first.checked_add(index.months()).expect("day"), cents)
        };
        (0..count).map(each).collect()
    }

    /// What `save_plan` writes.
    fn save(&mut self, said: &Said<'_>) {
        let replan = match self.book.replan(self.today, said) {
            Ok(replan) => replan,
            Err(Refusal::KeptTooMuch) => return self.tell("refused".to_owned()),
            Err(refusal) => {
                self.fault = Some(format!("the server refuses what the page asks for: {refusal:?}"));
                return;
            }
        };
        let book = &mut self.book;
        let gone = |part: &Instalment| said.given_up.contains(&part.id);
        book.given_up
            .extend(book.instalments.iter().filter(|part| gone(part)).cloned());
        book.given_up.extend(replan.added_given_up);
        book.instalments
            .retain(|part| !gone(part) && !replan.removed.contains(&part.id));
        for part in replan.added {
            self.last_id += 1;
            let id = self.last_id;
            book.instalments.push(Instalment { id, ..part });
        }
        book.instalments.sort_by_key(|part| (part.due_on, part.id));
        book.charged_before
            .retain(|version, _| !replan.typed_versions.contains(version));
        book.charged_before
            .extend(replan.version.map(|version| (version, said.charged_before_cents)));
        let fixed = self.book.fixed(self.today);
        let saved = fixed.all().iter().find(|fee| Some(fee.version) == replan.version);
        if saved.is_some_and(|fee| !fixed.is_planned(fee)) {
            self.fault = Some("the saved plan does not hold".to_owned());
        }
    }

    /// Some of the queue, or all of it.
    fn bill(&mut self) {
        let every = self.dice.one_in(2);
        for due in self.book.due(self.today) {
            if every || self.dice.one_in(2) {
                self.charge(due.source, due.amount_cents, true);
            }
        }
    }

    fn charge_elsewhere(&mut self) {
        let mut open = self.book.open_sources(self.today);
        if open.is_empty() || self.dice.one_in(8) {
            self.lines.push(Line {
                source: None,
                cents: 700,
                by_invoice: false,
            });
            return;
        }
        let due = open.swap_remove(self.dice.below(open.len() as i64) as usize);
        let part = self.dice.between(1, due.amount_cents);
        let cents = if self.dice.one_in(2) { part } else { due.amount_cents };
        self.charge(due.source, cents, false);
    }

    fn charge(&mut self, source: Source, cents: i64, by_invoice: bool) {
        self.tell(format!("{cents} for {source:?}, invoice: {by_invoice}"));
        self.lines.push(Line {
            source: Some(source),
            cents,
            by_invoice,
        });
    }

    /// Cancels an invoice or reverses an event.
    fn take_back(&mut self) {
        if !self.lines.is_empty() {
            let line = self.dice.below(self.lines.len() as i64) as usize;
            let line = self.lines.swap_remove(line);
            self.tell(format!("back: {line:?}"));
        }
    }

    fn close_or_reopen(&mut self) {
        let now = Month::of(self.today);
        let book = &mut self.book;
        if book.closed {
            book.reopened.push((book.closed_in.take(), now));
        } else {
            book.closed_in = (!self.dice.one_in(3)).then_some(now);
        }
        book.closed = !book.closed;
        let closed = format!("closed: {}", book.closed);
        self.tell(closed);
    }

    fn pass_to_another_client(&mut self) {
        self.book.client_id = Some(self.dice.between(1, 2));
        self.tell(format!("client {:?}", self.book.client_id));
    }

    fn wait(&mut self) {
        self.today = self.day_near(-5, 50);
    }
}

/// The story of the first seed of this thread that breaks a promise.
fn first_fault(mut seeds: impl Iterator<Item = u64>) -> Option<String> {
    seeds.find_map(|seed| {
        let mut history = History::new(seed);
        (0..STEPS).find_map(|_| {
            history.step();
            let fault = history.fault.take().or_else(|| history.check().err())?;
            Some(format!("seed {seed}: {fault}\n{}", history.told.join("\n")))
        })
    })
}

#[test]
fn no_history_bills_twice_or_forgets_a_fee() {
    let faults: Vec<String> = std::thread::scope(|scope| {
        let run = |first| scope.spawn(move || first_fault((first..HISTORIES).step_by(THREADS)));
        let threads: Vec<_> = (0..THREADS as u64).map(run).collect();
        let faults = threads.into_iter().filter_map(|thread| thread.join().expect("thread"));
        faults.collect()
    });
    assert!(faults.is_empty(), "{}", faults.join("\n\n"));
}
