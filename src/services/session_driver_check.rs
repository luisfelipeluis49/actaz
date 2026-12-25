//! Production start check for the session driver (#472, ADR 0062).
//!
//! A logout must end the session on the server. `cookie` keeps the session in the browser, `file` can write a deleted
//! session back, and `memory` belongs to one process and is lost with it.

use laravel::config::app::Environment;
use laravel::config::session::Driver;

use super::db_role_check::enforced;

/// The name of a driver that must not serve production, or `None` for `database`, `redis` and custom stores.
pub fn unsafe_driver(driver: &Driver) -> Option<&'static str> {
    match driver {
        Driver::Cookie => Some("cookie"),
        Driver::File => Some("file"),
        Driver::Memory => Some("memory"),
        Driver::Database | Driver::Redis | Driver::Custom(_) => None,
    }
}

/// Fails when `env` counts as production, `args` serve HTTP and `driver` cannot end a session safely.
pub fn check(env: Environment, args: &[String], driver: &Driver) -> laravel::Result<()> {
    if !enforced(&env, args) {
        return Ok(());
    }
    let Some(name) = unsafe_driver(driver) else {
        return Ok(());
    };
    Err(std::io::Error::other(format!(
        "refusing to start: SESSION_DRIVER={name} cannot end a session at logout; remove it or use `database` (see docs/deploy.md)"
    ))
    .into())
}

/// Part of the boot hook (`booted` in `src/app.rs`). It needs no database.
pub fn boot_check() -> laravel::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let config = laravel::config();
    check(config.app.env.clone(), &args, &config.session.driver)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn starts(env: Environment, command: &str, driver: &str) -> bool {
        let driver: Driver = driver.parse().expect("driver name");
        check(env, &[command.to_owned()], &driver).is_ok()
    }

    #[test]
    fn production_refuses_the_drivers_that_cannot_end_a_session() {
        for driver in ["cookie", "file", "memory"] {
            assert!(!starts(Environment::Production, "serve", driver), "{driver}");
        }
        for driver in ["database", "redis", "memcached"] {
            assert!(starts(Environment::Production, "serve", driver), "{driver}");
        }
        assert!(!starts(Environment::Other("prod".to_owned()), "serve", "cookie"));
    }

    #[test]
    fn the_message_names_the_driver_and_the_guide() {
        let error = check(Environment::Production, &[], &Driver::Cookie).expect_err("refused");
        let text = error.to_string();
        assert!(
            text.contains("SESSION_DRIVER=cookie") && text.contains("docs/deploy.md"),
            "{text}"
        );
    }

    #[test]
    fn commands_workers_and_other_environments_are_not_blocked() {
        for command in ["migrate", "db:seed", "queue:work", "schedule:work"] {
            assert!(starts(Environment::Production, command, "cookie"), "{command}");
        }
        assert!(starts(Environment::Local, "serve", "cookie"));
        assert!(starts(Environment::Testing, "serve", "memory"));
    }
}
