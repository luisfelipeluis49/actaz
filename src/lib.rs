#![recursion_limit = "256"]

mod app;
pub mod console;
pub mod http;
pub mod jobs;
pub mod listeners;
pub mod routes;
#[path = "../database/seeders/mod.rs"]
pub mod seeders;
pub mod testing;

/// The lower layers are the crate `actaz-core` (`crates/core/src/lib.rs`). Their files stay in this folder, and
/// `crate::services::…` and `app::services::…` stay the paths to use.
pub use actaz_core::{config, events, mail, models, services, support};
pub use app::{configure, create, without_start_checks};
