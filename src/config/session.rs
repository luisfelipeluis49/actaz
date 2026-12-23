use laravel::config::session::{Driver, Session};
use laravel::config::{self, Env};

/// Sessions live in the `sessions` table, encrypted, so that a logout ends them on the server (#472, ADR 0062).
/// laravel-rust alone keeps the whole session in the browser's cookie, which nobody can take back.
/// `SESSION_DRIVER` and `SESSION_ENCRYPT` still win; `services::session_driver_check` guards production.
#[config::section]
fn session(env: &Env) -> Session {
    Session {
        driver: env.get("SESSION_DRIVER").unwrap_or(Driver::Database),
        encrypt: env.get("SESSION_ENCRYPT").unwrap_or(true),
        ..Session::from_env(env)
    }
}
