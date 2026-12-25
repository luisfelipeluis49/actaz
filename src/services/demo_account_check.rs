//! Production start check for the demo accounts (#486, ADR 0090).
//!
//! Their password is public. Seeders before #486 created them in every environment, so a database from then can still
//! hold them. The list below is the only one: the demo seeder creates exactly these accounts.

use laravel::config::app::Environment;
use laravel::{db, hash};

use super::db_role_check::enforced;

pub struct DemoAccount {
    pub name: &'static str,
    pub email: &'static str,
    /// `profiles.name` of its access profile.
    pub profile: &'static str,
}

pub const DEMO_PASSWORD: &str = "password";

pub const DEMO_ACCOUNTS: [DemoAccount; 4] = [
    DemoAccount {
        name: "Administrador Demo",
        email: "admin@gammarogoncalves.com.br",
        profile: "Administrator",
    },
    DemoAccount {
        name: "Advogado Autônomo Demo",
        email: "autonomo@gammarogoncalves.com.br",
        profile: "AutonomousLawyer",
    },
    DemoAccount {
        name: "Advogado Supervisionado Demo",
        email: "supervisionado@gammarogoncalves.com.br",
        profile: "SupervisedLawyer",
    },
    DemoAccount {
        name: "Colaborador Demo",
        email: "colaborador@gammarogoncalves.com.br",
        profile: "Collaborator",
    },
];

/// What happened when the check ran.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Not production, or not serving HTTP.
    Skipped,
    /// The query failed; the app keeps booting, as it does for the database role (ADR 0076).
    Unverified,
    /// How many demo accounts can sign in with the demo password.
    Checked(usize),
}

/// Runs the check for `env` and process `args` against the current database connection.
pub async fn run(env: Environment, args: &[String]) -> Outcome {
    if !enforced(env, args) {
        return Outcome::Skipped;
    }
    match open_demo_accounts().await {
        Ok(count) => Outcome::Checked(count),
        Err(error) => {
            tracing::warn!(%error, "demo account check: the query failed; skipping");
            Outcome::Unverified
        }
    }
}

/// Part of the boot hook (`booted` in `src/app.rs`).
pub async fn boot_check() -> laravel::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    refuse(run(laravel::config().app.env.clone(), &args).await)
}

/// The error that stops the server when an account is open.
pub fn refuse(outcome: Outcome) -> laravel::Result<()> {
    match outcome {
        Outcome::Checked(count) if count > 0 => Err(std::io::Error::other(format!(
            "refusing to start: {count} demo account(s) can sign in with the public demo password; block them as \
             described under \"Demo accounts\" in docs/deploy.md"
        ))
        .into()),
        _ => Ok(()),
    }
}

/// Counts the demo accounts with an active membership and the demo password. Hashing is slow on purpose, so only
/// rows with a demo e-mail are hashed: none on a normal server.
async fn open_demo_accounts() -> laravel::Result<usize> {
    let emails = DEMO_ACCOUNTS.map(|account| account.email).join(",");
    let hashes = db::query!(
        "SELECT password FROM users
         WHERE lower(email) = ANY(string_to_array({emails}, ',')) AND deleted_at IS NULL
           AND EXISTS (SELECT 1 FROM firm_user WHERE firm_user.user_id = users.id AND firm_user.active
                       AND firm_user.status = 'ativo' AND firm_user.removed_at IS NULL)"
    )
    .select_as::<String>()
    .await?;
    let mut open = 0;
    for stored in hashes {
        open += usize::from(hash::check(DEMO_PASSWORD, &stored).await);
    }
    Ok(open)
}
