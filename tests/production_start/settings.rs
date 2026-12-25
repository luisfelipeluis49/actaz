use std::fmt::Debug;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use app::services::mail_delivery::mail_goes_to_the_log;
use app::services::production_settings_check::{check, warn};
use laravel::Application;
use laravel::foundation::ApplicationBuilder;
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Metadata, Subscriber};

use super::args;

/// A production application without a database. Nothing listens at the address, so no test touches a real one.
pub(super) fn production(extra: &[(&'static str, &'static str)]) -> ApplicationBuilder {
    as_production(app::configure(), extra)
}

pub(super) fn as_production(builder: ApplicationBuilder, extra: &[(&'static str, &'static str)]) -> ApplicationBuilder {
    builder
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_ENV", "production"),
            ("APP_KEY", "base64:MDEyMzQ1Njc4OTAxMjM0NTY3ODkwMTIzNDU2Nzg5MDE="),
            ("CACHE_STORE", "memory"),
            ("DATABASE_URL", "postgres://nobody@127.0.0.1:1/none"),
            ("MAIL_MAILER", "log"),
            ("OTEL_SDK_DISABLED", "true"),
            ("QUEUE_CONNECTION", "sync"),
            ("SESSION_DRIVER", "database"),
            ("TRUSTED_PROXIES", ""),
            ("DURABLE_FILES_ON_LOCAL_DISK", ""),
            ("WHATSAPP_PROVIDER", "fake"),
        ])
        .with_envs(extra.iter().copied())
}

fn serving(extra: &[(&'static str, &'static str)]) -> Result<(), String> {
    let app = production(extra).create();
    check(app.config(), &args(&["serve"])).map_err(|error| error.to_string())
}

#[test]
fn production_refuses_local_files_until_the_operator_accepts_them() {
    let error = serving(&[]).expect_err("refused");
    for part in [
        "vault",
        "filing_proofs",
        "DURABLE_FILES_ON_LOCAL_DISK=accepted",
        "docs/deploy.md",
    ] {
        assert!(error.contains(part), "{part}: {error}");
    }
    assert!(serving(&[("DURABLE_FILES_ON_LOCAL_DISK", "true")]).is_err());
    assert_eq!(serving(&[("DURABLE_FILES_ON_LOCAL_DISK", "accepted")]), Ok(()));
}

#[test]
fn one_local_disk_is_enough_and_object_storage_needs_no_acceptance() {
    let three = [
        ("VAULT_STORAGE_DRIVER", "s3"),
        ("PUBLIC_SITE_ASSETS_STORAGE_DRIVER", "s3"),
        ("FILING_PROOFS_STORAGE_DRIVER", "s3"),
    ];
    let error = serving(&three).expect_err("refused");
    assert!(
        error.contains("case_expense_receipts") && !error.contains("vault"),
        "{error}"
    );
    let all = [three.as_slice(), &[("CASE_EXPENSE_RECEIPTS_STORAGE_DRIVER", "s3")]].concat();
    assert_eq!(serving(&all), Ok(()));
}

#[test]
fn production_refuses_to_trust_everyone() {
    for everyone in ["*", "0.0.0.0/0", "::/0", "127.0.0.1,*", "0.0.0.0/1,128.0.0.0/1"] {
        let error = serving(&[
            ("DURABLE_FILES_ON_LOCAL_DISK", "accepted"),
            ("TRUSTED_PROXIES", everyone),
        ]);
        assert!(
            error.is_err_and(|error| error.contains("TRUSTED_PROXIES")),
            "{everyone}"
        );
    }
}

#[test]
fn commands_and_workers_are_not_refused() {
    let app = production(&[("TRUSTED_PROXIES", "*")]).create();
    for command in ["migrate", "db:seed", "firm:create", "queue:work", "schedule:work"] {
        assert!(check(app.config(), &args(&[command])).is_ok(), "{command}");
    }
}

#[test]
fn a_wrong_proxy_stops_the_start_and_is_named() {
    let error = production(&[("TRUSTED_PROXIES", "127.0.0.1,proxy.internal")])
        .try_create()
        .expect_err("refused")
        .to_string();
    assert!(
        error.contains("TRUSTED_PROXIES") && error.contains("proxy.internal"),
        "{error}"
    );
}

#[test]
fn a_wrong_tls_switch_stops_the_start_and_the_right_one_is_logged() {
    let error = production(&[("TLS_CLASSICAL_KEY_EXCHANGE", "clasical")]).try_create();
    let error = error.expect_err("refused").to_string();
    assert!(error.contains("TLS_CLASSICAL_KEY_EXCHANGE"), "{error}");
    for (value, logged) in [("true", true), ("false", false)] {
        let log = warnings_of("queue:work", &[("TLS_CLASSICAL_KEY_EXCHANGE", value)]);
        assert_eq!(log.contains("TLS_CLASSICAL_KEY_EXCHANGE"), logged, "{log}");
    }
}

/// Collects the warnings of the thread where it is the subscriber.
#[derive(Clone, Default)]
struct Warnings(Arc<Mutex<Vec<String>>>);

impl Subscriber for Warnings {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        *metadata.level() <= Level::WARN
    }
    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }
    fn record(&self, _: &Id, _: &Record<'_>) {}
    fn record_follows_from(&self, _: &Id, _: &Id) {}
    fn event(&self, event: &Event<'_>) {
        let mut line = Line(String::new());
        event.record(&mut line);
        self.0.lock().expect("not poisoned").push(line.0);
    }
    fn enter(&self, _: &Id) {}
    fn exit(&self, _: &Id) {}
}

struct Line(String);

impl Visit for Line {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        self.0.push_str(&format!("{field}={value:?} "));
    }
}

/// What the log of an application holds after its start. As in `Application::run`, the logger comes after the
/// application is put together and before it boots, so a warning written any earlier is lost (#450).
fn log_of_a_start(app: &Application) -> String {
    let warnings = Warnings::default();
    let _logger = tracing::subscriber::set_default(warnings.clone());
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    // The result depends on how the test program was called, because it decides what counts as serving.
    // After the warnings, a server waits for its database, and there is none here.
    let _ = runtime.block_on(async { tokio::time::timeout(Duration::from_secs(3), app.boot()).await });
    let lines = warnings.0.lock().expect("not poisoned");
    lines.join("\n")
}

#[test]
fn a_started_production_application_logs_its_risky_settings() {
    let log = log_of_a_start(&production(&[("DURABLE_FILES_ON_LOCAL_DISK", "accepted")]).create());
    assert!(log.contains("WHATSAPP_PROVIDER"), "{log}");
    assert!(
        log.contains("local disk") && log.contains("vault, public_site_assets"),
        "{log}"
    );
}

#[test]
fn a_misspelled_production_is_named_and_keeps_the_rules() {
    for name in ["prod", "Production"] {
        assert!(serving(&[("APP_ENV", name)]).is_err(), "{name}");
        // Also when the start is refused, because the unknown name is the reason.
        assert!(warnings_of("serve", &[("APP_ENV", name)]).contains(&format!("APP_ENV={name}")));
        let accepted = [("APP_ENV", name), ("DURABLE_FILES_ON_LOCAL_DISK", "accepted")];
        let log = log_of_a_start(&production(&accepted).create());
        assert!(
            log.contains(&format!("APP_ENV={name}")) && log.contains("WHATSAPP_PROVIDER"),
            "{log}"
        );
    }
}

/// The warnings of a process with these arguments.
fn warnings_of(command: &str, extra: &[(&'static str, &'static str)]) -> String {
    let app = production(extra).create();
    let warnings = Warnings::default();
    tracing::subscriber::with_default(warnings.clone(), || warn(app.config(), &args(&[command])));
    let lines = warnings.0.lock().expect("not poisoned");
    lines.join("\n")
}

#[test]
fn a_web_server_names_what_visitors_and_mails_would_suffer() {
    let risky = [("APP_URL", "http://erp.actaz.test"), ("TRUSTED_PROXIES", "")];
    let log = warnings_of("serve", &risky);
    for setting in ["MAIL_MAILER", "APP_URL", "TRUSTED_PROXIES is empty"] {
        assert!(log.contains(setting), "{setting}: {log}");
    }
    let worker = warnings_of("queue:work", &risky);
    assert!(
        worker.contains("MAIL_MAILER") && !worker.contains("APP_URL") && !worker.contains("TRUSTED_PROXIES"),
        "{worker}"
    );
    let fine = [
        ("APP_URL", "https://erp.actaz.test"),
        ("TRUSTED_PROXIES", "127.0.0.1"),
        ("MAIL_MAILER", "resend"),
        ("RESEND_API_KEY", "re_test"),
    ];
    let log = warnings_of("serve", &fine);
    for setting in ["MAIL_MAILER", "APP_URL", "TRUSTED_PROXIES"] {
        assert!(!log.contains(setting), "{setting}: {log}");
    }
}

#[test]
fn only_production_refuses_to_write_invitations_to_the_log() {
    for (env, refused) in [
        ("production", true),
        ("prod", true),
        ("staging", false),
        ("local", false),
    ] {
        let app = production(&[("APP_ENV", env)]).create();
        assert_eq!(mail_goes_to_the_log(app.config()), refused, "{env}");
    }
}

#[test]
fn nothing_is_logged_outside_production() {
    let log = log_of_a_start(&production(&[("APP_ENV", "local")]).create());
    assert!(
        !log.contains("WHATSAPP_PROVIDER") && !log.contains("local disk"),
        "{log}"
    );
}
