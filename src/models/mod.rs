pub mod activity_log;
pub mod appointment;
pub mod contact;
pub mod deadline;
pub mod firm;
pub mod legal_case;
pub mod profile;
pub mod task;
pub mod user;

pub use activity_log::{ActivityLog, record_activity};
pub use appointment::{Appointment, AppointmentFactory, AppointmentPolicy};
pub use contact::{Contact, ContactFactory, ContactPolicy};
pub use deadline::{Deadline, DeadlineFactory, DeadlinePolicy};
pub use firm::{FaqItem, Firm, FirmFactory, FirmPolicy};
pub use legal_case::{LegalCase, LegalCaseFactory, LegalCasePolicy};
pub use profile::{FirmUser, FirmUserPolicy, Permission, Profile, ProfileFactory, ProfilePermission};
pub use task::{Task, TaskFactory, TaskPolicy};
pub use user::{User, UserFactory};
