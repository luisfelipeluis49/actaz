//! Production start check for settings that lose files or trust everybody (#450, #486, ADR 0090).

use laravel::config::Config;
use laravel::config::app::Environment;

use super::db_role_check::{enforced, serves_http};
use super::mail_delivery::mail_goes_to_the_log;
use crate::config::deployment::{Deployment, counts_as_production};
use crate::config::filesystems::ephemeral_durable_disks;
use crate::config::services::Whatsapp;

/// Fails when a production web server (`args` serve HTTP) has a setting that is never right there.
pub fn check(config: &Config, args: &[String]) -> laravel::Result<()> {
    if !enforced(&config.app.env, args) {
        return Ok(());
    }
    let deployment = config.section::<Deployment>();
    if let Some(proxy) = deployment.too_wide_proxy() {
        return Err(refusal(&format!(
            "TRUSTED_PROXIES trusts {proxy}, a large part of all addresses, so strangers could choose the address that \
             ActaZ records; list only your proxies"
        )));
    }
    let local = ephemeral_durable_disks(config.section());
    if !local.is_empty() && !deployment.accepts_durable_files_on_local_disk() {
        return Err(refusal(&format!(
            "the files of {} are on a local disk; set their *_STORAGE_DRIVER=s3, or DURABLE_FILES_ON_LOCAL_DISK=accepted \
             if this disk survives a deploy and is backed up",
            local.join(", ")
        )));
    }
    Ok(())
}

fn refusal(reason: &str) -> laravel::Error {
    std::io::Error::other(format!("refusing to start: {reason} (see docs/deploy.md)")).into()
}

/// Logs the production settings that work but need attention. Every production process says it, workers and commands
/// included. Call it after boot has begun: before that, the framework has no logger and drops the message (#450).
pub fn warn(config: &Config, args: &[String]) {
    if !counts_as_production(&config.app.env) {
        return;
    }
    if let Environment::Other(name) = &config.app.env {
        tracing::warn!("APP_ENV={name} is not a known name; it counts as production. Write `production`");
    }
    if !config.section::<Whatsapp>().is_meta_provider() {
        tracing::warn!("WHATSAPP_PROVIDER is set to fake in production; WhatsApp Cloud API delivery is disabled");
    }
    if mail_goes_to_the_log(config) {
        tracing::warn!("MAIL_MAILER delivers nothing and writes e-mails, with their secret links, to the log");
    }
    if let Some(driver) = cache_of_one_process(config) {
        tracing::warn!(
            "CACHE_STORE={driver} is not shared between processes or restarts, so request limits and the links to reset \
             a password do not work reliably; use redis or database"
        );
    }
    let local = ephemeral_durable_disks(config.section());
    if !local.is_empty() {
        tracing::warn!(
            disks = %local.join(", "),
            "durable files are on a local disk in production; they are lost with this disk, so back it up"
        );
    }
    if config.section::<Deployment>().tls_classical_key_exchange {
        tracing::warn!(
            "TLS_CLASSICAL_KEY_EXCHANGE is on, so only the connections to object storage and SQS have post-quantum \
             protection; turn it off when every server accepts the new key exchange"
        );
    }
    if serves_http(args) {
        warn_about_the_way_in(config);
    }
}

/// The driver of a cache that forgets at a restart, or at once.
fn cache_of_one_process(config: &Config) -> Option<&str> {
    let driver = config.cache.stores.get(&config.cache.default)?.driver();
    matches!(driver, "memory" | "discard").then_some(driver)
}

/// How visitors reach the web server.
fn warn_about_the_way_in(config: &Config) {
    if !config.app.url.starts_with("https://") {
        tracing::warn!("APP_URL does not start with https://, so the session cookies are not `Secure`");
    }
    if config.section::<Deployment>().trusted_proxies().is_empty() {
        tracing::warn!(
            "TRUSTED_PROXIES is empty; behind a proxy, all visitors share its address and its login lock, and https is \
             not seen"
        );
    }
}

/// Part of the boot hook (`booted` in `src/app.rs`). It needs no database.
pub fn boot_check() -> laravel::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let config = laravel::config();
    // The warnings come first: an unknown APP_ENV explains why a refusal applies.
    warn(&config, &args);
    check(&config, &args)
}
