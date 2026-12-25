//! Least-privilege check for the runtime database role (#223, ADR 0076).
//!
//! ADR 0003 isolates tenants by `firm_id` in application code, not by Postgres row-level security. The
//! boot check therefore only guards against an over-privileged role. A role that owns its tables is expected
//! (it is also the migration role) and is never flagged.

use laravel::config::app::Environment;
use laravel::db;

use super::patient_query::ask;
use crate::config::deployment::counts_as_production;

/// Attributes of the runtime role, read from `pg_roles`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, db::FromRow)]
pub struct RoleAttributes {
    #[db(rename = "rolsuper")]
    pub superuser: bool,
    #[db(rename = "rolbypassrls")]
    pub bypass_rls: bool,
    #[db(rename = "rolcreaterole")]
    pub create_role: bool,
    #[db(rename = "rolcreatedb")]
    pub create_db: bool,
}

/// What the boot check does with a role.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Ok,
    Warn,
    Refuse,
}

/// What happened when the check ran.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Not production, or not serving HTTP.
    Skipped,
    /// `pg_roles` has no row for the role; the app keeps booting.
    Unverified,
    Checked(Verdict),
}

/// A superuser is refused; BYPASSRLS or CREATEROLE only warns. CREATEDB alone is tolerated.
pub fn assess(role: RoleAttributes) -> Verdict {
    if role.superuser {
        Verdict::Refuse
    } else if role.bypass_rls || role.create_role {
        Verdict::Warn
    } else {
        Verdict::Ok
    }
}

/// True when the process serves HTTP: `app`, `app serve` or `app --port 80`, never `migrate`, `db:seed` or other commands.
///
/// The framework boots before it picks the command, so the arguments are the only signal at boot. An
/// unrecognized shape (for example a global option with a value before the command) counts as a console command.
pub fn serves_http(args: &[String]) -> bool {
    let mut previous = "";
    let command = args.iter().find(|arg| {
        let serve_option_value = matches!(previous, "--port" | "--host");
        previous = arg.as_str();
        !arg.starts_with('-') && !serve_option_value
    });
    command.is_none_or(|arg| arg == "serve")
}

/// The start checks run where the rules of production apply, and only while serving HTTP.
pub fn enforced(env: &Environment, args: &[String]) -> bool {
    counts_as_production(env) && serves_http(args)
}

/// Runs the check for `env` and process `args` against the current database connection.
pub async fn run(env: Environment, args: &[String]) -> laravel::Result<Outcome> {
    if !enforced(&env, args) {
        return Ok(Outcome::Skipped);
    }
    let Some(role) = ask("database role check", current_role).await? else {
        tracing::warn!("database role check: no pg_roles row for current_user; skipping");
        return Ok(Outcome::Unverified);
    };
    let verdict = assess(role);
    log_verdict(verdict, role);
    Ok(Outcome::Checked(verdict))
}

/// The boot hook (`booted` in `src/app.rs`): refuses to start for a superuser, and when the database does
/// not answer.
pub async fn boot_check() -> laravel::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(laravel::config().app.env.clone(), &args).await? {
        Outcome::Checked(Verdict::Refuse) => Err(std::io::Error::other(
            "refusing to start: the database role is a superuser; use a role without SUPERUSER (see docs/deploy.md)",
        )
        .into()),
        _ => Ok(()),
    }
}

/// Reads the attributes of `current_user`, or `None` when `pg_roles` has no row for it.
pub async fn current_role() -> laravel::Result<Option<RoleAttributes>> {
    db::query!("SELECT rolsuper, rolbypassrls, rolcreaterole, rolcreatedb FROM pg_roles WHERE rolname = current_user")
        .select_one_as::<RoleAttributes>()
        .await
}

fn log_verdict(verdict: Verdict, role: RoleAttributes) {
    if verdict == Verdict::Warn {
        tracing::warn!(
            bypass_rls = role.bypass_rls,
            create_role = role.create_role,
            "the database role has BYPASSRLS or CREATEROLE; grant only the privileges the app needs (ADR 0076)"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn role(bits: u8) -> RoleAttributes {
        RoleAttributes {
            superuser: bits & 1 != 0,
            bypass_rls: bits & 2 != 0,
            create_role: bits & 4 != 0,
            create_db: bits & 8 != 0,
        }
    }

    fn expected(role: RoleAttributes) -> Verdict {
        match (role.superuser, role.bypass_rls || role.create_role) {
            (true, _) => Verdict::Refuse,
            (false, true) => Verdict::Warn,
            (false, false) => Verdict::Ok,
        }
    }

    #[test]
    fn all_sixteen_attribute_combinations_have_a_verdict() {
        for bits in 0..16 {
            assert_eq!(assess(role(bits)), expected(role(bits)), "bits {bits:04b}");
        }
    }

    #[test]
    fn named_cases() {
        assert_eq!(assess(role(0)), Verdict::Ok);
        assert_eq!(assess(role(8)), Verdict::Ok);
        assert_eq!(assess(role(2)), Verdict::Warn);
        assert_eq!(assess(role(4)), Verdict::Warn);
        assert_eq!(assess(role(1)), Verdict::Refuse);
        assert_eq!(assess(role(15)), Verdict::Refuse);
    }

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn only_serving_counts_as_http() {
        assert!(serves_http(&args(&[])));
        assert!(serves_http(&args(&["serve"])));
        assert!(serves_http(&args(&["--port", "80"])));
        for command in ["migrate", "db:seed", "vault:sweep-orphans", "route:list"] {
            assert!(!serves_http(&args(&[command, "--force"])), "{command}");
        }
    }

    #[test]
    fn enforced_only_in_production_while_serving() {
        assert!(enforced(&Environment::Production, &args(&["serve"])));
        assert!(enforced(&Environment::Other("prod".to_owned()), &args(&["serve"])));
        assert!(!enforced(&Environment::Production, &args(&["migrate"])));
        assert!(!enforced(&Environment::Local, &args(&["serve"])));
        assert!(!enforced(&Environment::Testing, &args(&[])));
    }
}
