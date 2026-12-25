use std::collections::BTreeMap;

use super::super::super::fixed::Standing;
use super::*;

/// What a fixed fee was agreed for, and what came of it.
struct Account {
    fee: oracle::Fee,
    parts: Vec<Instalment>,
    /// Billed, charged elsewhere, and typed as charged before.
    done: i64,
    given_up: i64,
}

impl Account {
    fn chargeable(&self) -> i64 {
        (self.fee.total - self.done).max(0)
    }

    fn owed(&self) -> i64 {
        (self.fee.total - self.done - self.given_up).max(0)
    }

    fn has(&self, source: Source) -> bool {
        self.parts.iter().any(|part| Source::Instalment(part.id) == source)
    }
}

/// What the queue and the case show.
struct Shown {
    due: Vec<Due>,
    sources: Vec<Due>,
    missing: Vec<(&'static str, i64)>,
}

impl Shown {
    fn says(&self, code: &str) -> bool {
        self.missing.iter().any(|(said, _)| *said == code)
    }
}

/// The lines of a price that is used up. One can have zero cents.
fn used_up(shown: &Shown) -> usize {
    let lines = shown.missing.iter().filter(|(said, _)| *said == "fixo_ja_cobrado");
    lines.count()
}

type Check = Result<(), String>;

fn ensure(holds: bool, fault: impl Fn() -> String) -> Check {
    if holds { Ok(()) } else { Err(fault()) }
}

impl History {
    pub(super) fn check(&self) -> Check {
        let shown = Shown {
            due: self.book.due(self.today),
            sources: self.book.open_sources(self.today),
            missing: self.book.missing(self.today),
        };
        let mut offered = BTreeSet::new();
        for due in &shown.due {
            ensure(offered.insert(due.source), || format!("offered twice: {due:?}"))?;
            ensure(!self.is_billed(due.source), || format!("billed before: {due:?}"))?;
            ensure(due.amount_cents > 0, || format!("nothing is left: {due:?}"))?;
        }
        let accounts = self.accounts();
        for (version, account) in &accounts {
            self.check_price(account, &shown)
                .map_err(|fault| format!("fee {version}: {fault}"))?;
            self.check_offers(account, &shown)
                .map_err(|fault| format!("fee {version}: {fault}"))?;
        }
        self.check_strays(&accounts, &shown)?;
        self.check_lines(&accounts, &shown)?;
        self.check_plan(&accounts)?;
        self.check_months(&shown)
    }

    fn is_billed(&self, source: Source) -> bool {
        self.lines
            .iter()
            .any(|line| line.by_invoice && line.source == Some(source))
    }

    /// Billed or charged elsewhere.
    fn done(&self, source: Source) -> i64 {
        let own = self.lines.iter().filter(|line| line.source == Some(source));
        own.map(|line| line.cents).sum()
    }

    fn rest(&self, part: &Instalment) -> i64 {
        part.amount_cents - self.done(Source::Instalment(part.id))
    }

    fn accounts(&self) -> BTreeMap<i32, Account> {
        let owners = oracle::owners(&self.book.terms);
        let fees = oracle::fees(&self.book.terms, self.today)
            .into_iter()
            .map(|(version, fee)| {
                let own = |stored: i32| owners.get(&stored) == Some(&version);
                let parts = self.book.instalments.iter().filter(|part| own(part.version));
                let parts: Vec<Instalment> = parts.cloned().collect();
                let charged: i64 = parts.iter().map(|part| self.done(Source::Instalment(part.id))).sum();
                let typed = self.book.charged_before.iter().filter(|(version, _)| own(**version));
                let given_up = self.book.given_up.iter().filter(|part| own(part.version));
                let account = Account {
                    fee,
                    parts,
                    done: charged + typed.map(|(_, cents)| cents).sum::<i64>(),
                    given_up: given_up.map(|part| part.amount_cents).sum(),
                };
                (version, account)
            });
        fees.collect()
    }

    /// No fee comes to more than what was agreed, and each line goes to who agreed it.
    fn check_price(&self, account: &Account, shown: &Shown) -> Check {
        let offered = shown.due.iter().filter(|due| account.has(due.source));
        let total: i64 = offered.clone().map(|due| due.amount_cents).sum();
        ensure(total <= account.chargeable(), || {
            format!("{total} offered, {} left", account.chargeable())
        })?;
        for due in offered.chain(shown.sources.iter().filter(|due| account.has(due.source))) {
            ensure(due.client_id == account.fee.client, || format!("wrong client: {due:?}"))?;
            ensure(due.amount_cents <= account.chargeable(), || {
                format!("too much: {due:?}")
            })?;
            let part = account
                .parts
                .iter()
                .find(|part| Source::Instalment(part.id) == due.source);
            let part = part.expect("part");
            ensure(due.amount_cents <= self.rest(part), || {
                format!("above its rest: {due:?}")
            })?;
            let ended = account.fee.ended.is_some_and(|end| part.due_on >= end);
            ensure(!ended || self.is_billed(due.source), || format!("replaced: {due:?}"))?;
        }
        Ok(())
    }

    /// The rest of its instalments that an invoice has, and of those that none has.
    fn rests(&self, account: &Account) -> (i64, i64) {
        let rest = |billed| {
            let own = account.parts.iter();
            let own = own.filter(|part| self.is_billed(Source::Instalment(part.id)) == billed);
            own.map(|part| self.rest(part)).sum::<i64>()
        };
        (rest(true).min(account.owed()), rest(false))
    }

    /// The instalments of a fee in force are what is left of it, or none is offered. Those of a fee that ended are
    /// offered when they were due before.
    fn check_offers(&self, account: &Account, shown: &Shown) -> Check {
        let (undone, open) = self.rests(account);
        let offers = |part: &Instalment| shown.due.iter().any(|due| due.source == Source::Instalment(part.id));
        let is_open = |part: &&Instalment| !self.is_billed(Source::Instalment(part.id)) && self.rest(part) > 0;
        let owed = |part: &&Instalment| match account.fee.ended {
            None => open == account.owed() - undone && (part.due_on - self.today).get_days() <= 30,
            Some(end) => part.due_on < end,
        };
        let owed: Vec<&Instalment> = account.parts.iter().filter(is_open).filter(owed).collect();
        let cents: i64 = owed.iter().map(|part| self.rest(part)).sum();
        let waits = self.book.unanswered(self.today).is_some() || cents > account.chargeable() - undone;
        for part in &account.parts {
            let should = !waits && owed.iter().any(|owed| owed.id == part.id);
            ensure(offers(part) == should, || {
                format!("offered: {}, {part:?}", offers(part))
            })?;
        }
        Ok(())
    }

    /// Whatever is owed and not offered has a line, with all its cents.
    fn check_lines(&self, accounts: &BTreeMap<i32, Account>, shown: &Shown) -> Check {
        let mut lines = BTreeMap::<&str, i64>::new();
        for account in accounts.values() {
            for (code, cents) in self.lines_of(account, shown) {
                *lines.entry(code).or_default() += cents;
            }
        }
        let above = |account: &Account| account.done + account.given_up - account.fee.total;
        lines.insert("fixo_ja_cobrado", self.used_up(accounts).map(above).sum());
        self.add_strays(accounts, &mut lines);
        self.add_months(&mut lines);
        let waits = self.book.unanswered(self.today).is_some();
        ensure(!waits || shown.says("sem_resposta"), || "no question".to_owned())?;
        let lines = lines.into_iter();
        for (code, cents) in lines.filter(|(code, _)| !waits || *code == "abatimento_desfeito") {
            let said = shown.missing.iter().filter(|(said, _)| *said == code);
            let said: i64 = said.map(|(_, cents)| cents).sum();
            ensure(said == cents, || format!("{code}: {said} said, {cents} expected"))?;
        }
        ensure(waits || self.used_up(accounts).count() == used_up(shown), || {
            format!("{} fees are used up", self.used_up(accounts).count())
        })
    }

    /// The fees with a price that nobody saved a plan with, and of which nothing is left.
    fn used_up<'a>(&'a self, accounts: &'a BTreeMap<i32, Account>) -> impl Iterator<Item = &'a Account> {
        let done = |account: &Account| account.done + account.given_up;
        let accounts = accounts
            .values()
            .filter(move |account| done(account) > 0 && account.owed() == 0);
        accounts.filter(|account| {
            let newest = &self.book.terms[account.fee.newest as usize - 1];
            !self.knew(newest)
        })
    }

    /// Somebody saved the plan when this version was in force.
    fn knew(&self, terms: &Terms) -> bool {
        let first_day = |day| oracle::first_day(&self.book.terms, day);
        let begun = |day| terms.effective_on <= first_day(day);
        terms.version <= self.book.planned_version && self.book.planned_on.is_some_and(begun)
    }

    fn lines_of(&self, account: &Account, shown: &Shown) -> [(&'static str, i64); 3] {
        let (undone, open) = self.rests(account);
        let left = account.owed() - undone;
        let offered = shown.due.iter().filter(|due| account.has(due.source));
        let offered: i64 = offered.map(|due| due.amount_cents).sum();
        let unplanned = match account.fee.ended {
            Some(_) => ("fixo_sem_cobranca", (left - open).max(0)),
            None if open == left => ("sem_cobranca", 0),
            None if open > 0 => ("cobranca_diferente", left),
            None => ("sem_cobranca", left),
        };
        let replaced = account.fee.ended.map_or(0, |_| open - offered);
        [
            ("abatimento_desfeito", undone),
            unplanned,
            ("parcelas_substituidas", replaced),
        ]
    }

    /// The instalments of a fee that was replaced from its beginning. Those of one that begins later only wait.
    fn add_strays(&self, accounts: &BTreeMap<i32, Account>, lines: &mut BTreeMap<&str, i64>) {
        let known = |part: &Instalment| {
            accounts
                .values()
                .any(|account| account.has(Source::Instalment(part.id)))
        };
        let strays = self.book.instalments.iter().filter(|part| !known(part));
        let strays = strays.filter(|part| !self.is_billed(Source::Instalment(part.id)));
        let strays = strays.filter(|part| oracle::is_void(&self.book.terms, part.version, self.today));
        *lines.entry("parcelas_substituidas").or_default() += strays.map(|part| self.rest(part)).sum::<i64>();
    }

    /// The billed months that have a rest, and the price of the last month when nobody planned them.
    fn add_months(&self, lines: &mut BTreeMap<&str, i64>) {
        let book = &self.book;
        let now = Month::of(self.today).max(book.agreed_month().expect("month"));
        let price = |month| oracle::month(&book.terms, month).map_or(0, |(price, _)| price);
        let rest = |month| (price(month) - self.done(Source::Month(month))).max(0);
        let billed = |month: &Month| self.is_billed(Source::Month(*month));
        // A billed month can lie before a corrected beginning, but then it has no price.
        let undone = Month::until(book.agreed_month(), now).filter(billed).map(rest);
        *lines.entry("abatimento_desfeito").or_default() += undone.sum::<i64>();
        let open = Month::until(book.agreed_month(), now).filter(|month| !billed(month) && rest(*month) > 0);
        let open = open
            .filter(|month| !self.is_paused(*month) && !self.is_over(*month))
            .last();
        let open = open.filter(|_| book.first_month.is_none());
        *lines.entry("sem_cobranca").or_default() += open.map_or(0, price);
    }

    fn is_paused(&self, month: Month) -> bool {
        let covers = |(from, to): &(Month, Option<Month>)| *from <= month && to.is_none_or(|to| month <= to);
        self.book.pauses.iter().any(covers)
    }

    fn is_over(&self, month: Month) -> bool {
        self.book.closed_in.is_some_and(|closed| month > closed)
    }

    /// An instalment of a fee that never began is not offered.
    fn check_strays(&self, accounts: &BTreeMap<i32, Account>, shown: &Shown) -> Check {
        for due in shown
            .due
            .iter()
            .filter(|due| matches!(due.source, Source::Instalment(_)))
        {
            let known = accounts.values().any(|account| account.has(due.source));
            ensure(known, || format!("of a fee that never was: {due:?}"))?;
        }
        Ok(())
    }

    /// The form never asks for more than what is left of the fee that it plans.
    fn check_plan(&self, accounts: &BTreeMap<i32, Account>) -> Check {
        let fixed = self.book.fixed(self.today);
        let standing = fixed.all().iter().filter(|fee| fee.was_in_force);
        for fee in standing {
            let account = accounts.get(&fee.version);
            let account = account.ok_or_else(|| format!("not agreed: {fee:?}"))?;
            let ended = match fee.standing {
                Standing::Ended(on) => Some(on),
                _ => None,
            };
            let same =
                (fee.client_id, fee.total_cents, ended) == (account.fee.client, account.fee.total, account.fee.ended);
            ensure(same, || format!("another fee: {fee:?}"))?;
            ensure(fixed.left_cents(fee) == account.owed(), || {
                format!("{} left of {fee:?}", account.owed())
            })?;
        }
        let planned = fixed.planned().map_or(0, |fee| accounts[&fee.version].owed());
        ensure(self.book.left_to_plan(self.today) == planned, || {
            format!("{planned} to plan")
        })
    }

    /// A month is offered with its whole rest to who agreed it, unless a person left it out.
    fn check_months(&self, shown: &Shown) -> Check {
        let book = &self.book;
        for month in Month::until(book.agreed_month(), Month::of(self.today)) {
            let source = Source::Month(month);
            let Some((price, newest)) = oracle::month(&book.terms, month) else {
                ensure(!shown.due.iter().any(|due| due.source == source), || {
                    format!("{month:?} has no price")
                })?;
                continue;
            };
            let rest = (price - self.done(source)).max(0);
            if let Some(due) = shown.due.iter().find(|due| due.source == source) {
                let same = due.amount_cents == rest && due.client_id == newest.client_id;
                ensure(same, || format!("{rest} left of {due:?}"))?;
                continue;
            }
            let before = book.first_month.is_some_and(|first| month < first);
            let outside = before || book.last_month.is_some_and(|last| month > last);
            let left_out = outside && (self.knew(newest) || shown.says("fora_do_periodo"));
            let unplanned = book.first_month.is_none() && shown.says("sem_cobranca");
            let told = left_out || unplanned || self.is_billed(source) && shown.says("abatimento_desfeito");
            let excused = self.is_paused(month) || self.is_over(month);
            ensure(rest == 0 || told || excused, || format!("{month:?} is silent"))?;
        }
        Ok(())
    }
}
