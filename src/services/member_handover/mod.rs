//! The open work of a person who leaves the firm, and who takes it over (#519, ADR 0019).
//!
//! A removed member must not stay responsible for a case, a deadline or a task: nobody would do the work. So the
//! administrator says for each kind of open work who takes it. A deadline always needs a person; the others may stay
//! "sem responsável". Closed work keeps the person it had.
//!
//! What the administrator may not see (sealed and confidential cases, `docs/domain/sealed-cases.md`) is not counted and
//! not named. It goes to somebody who may already see it.

mod assign;
mod history;
mod left_behind;
mod sight;
mod successors;
mod transfer;
mod work;

use std::collections::{BTreeMap, HashMap};

pub use history::{HANDED_OVER, RESPONSIBLE_CHANGED};
pub use left_behind::{hand_left_work_over, left_work_behind};
pub use successors::{Successor, successors};
pub use transfer::hand_over;
pub use work::{OpenWork, WorkKind, open_work, visible_counts};

/// The answer for one kind of work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// The user who takes the work over.
    Person(i64),
    /// "Sem responsável".
    Nobody,
}

/// What the administrator chose, by kind. A kind that is missing was not answered.
pub type Answers = HashMap<WorkKind, Answer>;

/// How many items of each kind changed hands.
pub type Moved = BTreeMap<WorkKind, usize>;
