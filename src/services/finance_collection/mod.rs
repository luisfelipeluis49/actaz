//! Cash flow, delinquency, contract charges and collection reminders (#48).
mod cash_flow;
mod charges;
mod indices;
mod reminders;

pub use cash_flow::*;
pub use charges::*;
pub use indices::*;
pub use reminders::*;

pub const DEFAULT_REMINDER_OFFSETS: [i16; 5] = [-2, 3, 7, 15, 30];
