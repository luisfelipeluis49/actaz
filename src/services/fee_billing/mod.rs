//! Agreed fees billed by the calendar (#519, ADR 0099): a monthly fee once for each month and a fixed fee by its
//! instalments. A person says how in the case, and always confirms the invoice.

mod book;
mod events;
mod load;
mod plan;

pub use book::{Due, FIXED, FeeBook, Instalment, MONTHLY, Month, Source, Terms};
pub(crate) use events::ensure_event_is_new_tx;
pub use load::{book, books};
pub(crate) use load::{book_tx, instalment_case_tx};
pub use plan::{Pause, PlanInput, PlannedInstalment, save_plan};
