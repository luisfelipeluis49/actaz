pub mod court_calendar;
mod demo;
mod demo_website;
mod reference;

use laravel::config::app::Environment;
use laravel::db::seeder;

pub use demo::seed_supervision_opportunity;

/// Runs on every deploy (`db:seed --force`), so it only adds what is missing (#486, ADR 0090).
#[seeder(default, without_events)]
pub async fn database() -> laravel::Result<()> {
    seed_for(&laravel::config().app.env).await
}

/// The part that every environment gets, as a seeder of its own.
#[seeder(without_events)]
pub async fn reference_data() -> laravel::Result<()> {
    reference::seed().await
}

/// Reference data for every environment. The demo firm and its accounts, whose password is public, only for `local` and
/// `testing`: every other name, also a misspelled one, gets none.
pub async fn seed_for(environment: &Environment) -> laravel::Result<()> {
    reference::seed().await?;
    if matches!(environment, Environment::Local | Environment::Testing) {
        demo::seed().await?;
    }
    Ok(())
}
