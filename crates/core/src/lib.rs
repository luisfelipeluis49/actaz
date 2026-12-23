//! The layers of ActaZ below its jobs and pages (`docs/adr/0089-layers-and-crates.md`). `app` lists these modules again,
//! so `app::services::…` stays the path to use. The files stay in the folders of the repository's `src/`.
#![recursion_limit = "256"]

#[path = "../../../src/config/mod.rs"]
pub mod config;
#[path = "../../../src/events/mod.rs"]
pub mod events;
#[path = "../../../src/mail/mod.rs"]
pub mod mail;
#[path = "../../../src/models/mod.rs"]
pub mod models;
#[path = "../../../src/services/mod.rs"]
pub mod services;
#[path = "../../../src/support/mod.rs"]
pub mod support;

use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers what laravel-rust finds by the name of a crate: config sections, services, listeners, commands and
/// scheduled tasks. It searches only `app` by itself and skips every other crate without a word.
pub struct CoreServiceProvider;

impl ServiceProvider for CoreServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
    }
}
