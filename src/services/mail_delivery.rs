//! Whether an e-mail with a secret link reaches its reader (#486, ADR 0090).

use laravel::config::Config;

use crate::config::deployment::counts_as_production;

/// True when e-mails end in the log. In production that delivers nothing, and whoever reads the log can use the links.
pub fn mail_goes_to_the_log(config: &Config) -> bool {
    let mailer = config.mail.mailers.get(&config.mail.default);
    counts_as_production(&config.app.env) && mailer.is_none_or(|mailer| mailer.driver() == "log")
}
