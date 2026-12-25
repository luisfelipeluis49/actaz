//! What a saved plan changes in the instalments of a case. No query and no clock, like [`FeeBook`].
use std::collections::BTreeSet;

use laravel::time::civil::Date;

use super::book::FeeBook;
use super::fixed::{FixedFee, Standing};
use super::instalments::{FixedBook, Hold, Instalment};

/// What a person says of the fixed fees in the form.
pub struct Said<'a> {
    /// Instalments of another fee than the planned one, which are not to be charged any more.
    pub given_up: &'a [i64],
    /// The versions of the ended fees of which nobody will charge what has no instalment. See
    /// [`FixedBook::unplanned_cents`].
    pub given_up_rests: &'a [i32],
    /// The day and the cents of each instalment that takes the place of the open ones.
    pub instalments: &'a [(Date, i64)],
    /// Of the planned fee.
    pub charged_before_cents: i64,
}

/// What to write down.
#[derive(Debug, Default)]
pub struct Replan {
    /// The planned fee; `None` for a case without one in force.
    pub version: Option<i32>,
    /// The versions under which the amount charged before was written down until now.
    pub typed_versions: Vec<i32>,
    pub removed: Vec<i64>,
    /// Without their ids.
    pub added: Vec<Instalment>,
    /// The rests that are given up, each as one instalment, so that it counts as done and stays on the list.
    pub added_given_up: Vec<Instalment>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The page showed something else than what there is now.
    Outdated,
    /// Instalments that are charged in part come to more than the fee.
    KeptTooMuch,
    /// No fixed fee is in force, so the instalments can only become less.
    NotInForce,
    Total {
        planned: i64,
        left: i64,
    },
}

impl FeeBook {
    /// Reads the form against what there is now.
    pub fn replan(&self, today: Date, said: &Said<'_>) -> Result<Replan, Refusal> {
        let before = self.fixed(today);
        let rests = said.given_up_rests.iter().map(|version| before.rest_given_up(*version));
        let added_given_up = rests.collect::<Option<Vec<_>>>().ok_or(Refusal::Outdated)?;
        let mut after = self.clone();
        for id in said.given_up {
            let index = after.instalments.iter().position(|part| part.id == *id);
            let index = index.filter(|index| before.hold(&after.instalments[*index]) == Hold::Earlier);
            after
                .given_up
                .push(after.instalments.remove(index.ok_or(Refusal::Outdated)?));
        }
        let Some(fee) = before.planned() else {
            return if said.instalments.is_empty() {
                Ok(Replan {
                    added_given_up,
                    ..Replan::default()
                })
            } else {
                Err(Refusal::NotInForce)
            };
        };
        let typed_versions = before.typed_versions(fee);
        after
            .charged_before
            .retain(|version, _| !typed_versions.contains(version));
        after.charged_before.insert(fee.version, said.charged_before_cents);
        let open: Vec<&Instalment> = self.editable_instalments(today).collect();
        check_total(&after.fixed(today), fee, said)?;
        Ok(Replan {
            version: Some(fee.version),
            typed_versions,
            removed: open.iter().map(|part| part.id).collect(),
            added: self.added(&before, fee, said),
            added_given_up,
        })
    }

    /// The instalments belong to the planned fee and to the client who agreed it, whatever changes later.
    fn added(&self, before: &FixedBook<'_>, fee: &FixedFee, said: &Said<'_>) -> Vec<Instalment> {
        let (numbers, total) = self.numbers(before, fee, said.instalments.len());
        let mut parts = said.instalments.to_vec();
        parts.sort_by_key(|part| part.0);
        let part = |((due_on, amount_cents), number)| Instalment {
            id: 0,
            version: fee.version,
            client_id: fee.client_id.or(self.client_id),
            number,
            total,
            due_on,
            amount_cents,
        };
        parts.into_iter().zip(numbers).map(part).collect()
    }

    /// The numbers of `count` new instalments, and of how many each one is. One of the same fee that stays, or that was
    /// given up, keeps its number, which the client may have read, so the new ones take only what is free.
    fn numbers(&self, before: &FixedBook<'_>, fee: &FixedFee, count: usize) -> (Vec<i32>, i32) {
        let kept = self.instalments.iter().filter(|part| before.hold(part) != Hold::Open);
        let own = kept
            .chain(&self.given_up)
            .filter(|part| before.fee(part).is_some_and(|own| own.version == fee.version));
        let kept: BTreeSet<i32> = own.map(|part| part.number).collect();
        let free: Vec<i32> = (1..).filter(|number| !kept.contains(number)).take(count).collect();
        let highest = kept.iter().chain(&free).max().copied().unwrap_or(1);
        (free, highest)
    }
}

impl FixedBook<'_> {
    fn rest_given_up(&self, version: i32) -> Option<Instalment> {
        let fee = self.all().iter().find(|fee| fee.version == version)?;
        let Standing::Ended(due_on) = fee.standing else {
            return None;
        };
        let amount_cents = self.unplanned_cents(fee);
        (amount_cents > 0).then_some(Instalment {
            id: 0,
            version,
            client_id: fee.client_id,
            number: 1,
            total: 1,
            due_on,
            amount_cents,
        })
    }
}

/// The open instalments of a fixed fee are all that is left of it.
fn check_total(after: &FixedBook<'_>, fee: &FixedFee, said: &Said<'_>) -> Result<(), Refusal> {
    let planned: i64 = said.instalments.iter().map(|part| part.1).sum();
    let left = after.cents_to_plan(fee);
    if left < 0 {
        return Err(Refusal::KeptTooMuch);
    }
    if planned == left {
        Ok(())
    } else {
        Err(Refusal::Total { planned, left })
    }
}
