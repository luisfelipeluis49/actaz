//! Production start check for settings that lose files or trust everybody (#450, #486, ADR 0090).

use laravel::config::Config;

use super::db_role_check::serves_http;
use crate::config::deployment::Deployment;
use crate::config::filesystems::ephemeral_durable_disks;
use crate::config::services::Whatsapp;

/// Fails when a production web server (`args` serve HTTP) has a setting that is never right there.
pub fn check(config: &Config, args: &[String]) -> laravel::Result<()> {
    if !config.app.env.is_production() || !serves_http(args) {
        return Ok(());
    }
    let deployment = config.section::<Deployment>();
    if deployment.trusts_everyone() {
        return Err(refusal(
            "TRUSTED_PROXIES trusts every address, so any visitor could choose the address that ActaZ records; list only \
             the addresses of your proxies",
        ));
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
pub fn warn(config: &Config) {
    if !config.app.env.is_production() {
        return;
    }
    if !config.section::<Whatsapp>().is_meta_provider() {
        tracing::warn!("WHATSAPP_PROVIDER is set to fake in production; WhatsApp Cloud API delivery is disabled");
    }
    let local = ephemeral_durable_disks(config.section());
    if !local.is_empty() {
        tracing::warn!(
            disks = %local.join(", "),
            "durable files are on a local disk in production; they are lost with this disk, so back it up"
        );
    }
}

/// Part of the boot hook (`booted` in `src/app.rs`). It needs no database.
pub fn boot_check() -> laravel::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let config = laravel::config();
    check(&config, &args)?;
    warn(&config);
    Ok(())
}
