//! Agreed fees billed by the calendar (#519, ADR 0099): a monthly fee once for each month and a fixed fee by its
//! instalments. A person says how in the case, and always confirms the invoice.

mod book;
mod claims;
mod events;
mod fixed;
mod instalments;
mod load;
mod month;
mod plan;
mod replan;
mod standing;
mod terms;

pub use book::{Due, FeeBook, Source};
pub use claims::{ChargedBy, Claim, EventTarget, SourceView};
pub(crate) use events::{chosen_target_tx, ensure_event_is_new_tx};
pub use fixed::FixedFee;
pub use instalments::{FixedBook, Hold, Instalment};
pub use load::{book, books, contact_names, name_other_clients};
pub(crate) use load::{book_tx, instalment_case_tx, read_versions};
pub use month::Month;
pub use plan::{Pause, PlanInput, PlannedInstalment, save_plan};
pub use standing::{StandingFee, standing, ticked};
pub use terms::{FIXED, InForce, MONTHLY, Period, SUCCESS, Terms, mixes_clients, periods};
