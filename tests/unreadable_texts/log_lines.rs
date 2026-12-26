//! The fault is in the log once for each record, with table and ID and without content.

use std::fmt::Debug;
use std::sync::{Arc, Mutex};

use app::support::lenient_encrypted::report_unreadable;
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Metadata, Subscriber};

use super::*;

/// Collects the errors of the thread where it is the subscriber.
#[derive(Clone, Default)]
struct Errors(Arc<Mutex<Vec<String>>>);

impl Subscriber for Errors {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        *metadata.level() == Level::ERROR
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

/// An ID that no other test has: the program remembers what it reported, and all tests are one program.
async fn with_own_id(office: &Office, id: i64) -> laravel::Result<String> {
    let lost = lost()?;
    db::query!(
        "INSERT INTO legal_cases (id, firm_id, case_type, title, status, is_sealed, strict_seal, sealed_text,
                                  created_at, updated_at)
         VALUES ({id}, {office.firm.id}, 'judicial', 'Processo sigiloso', 'active', true, false, {lost}, now(), now())"
    )
    .insert()
    .await?;
    Ok(lost)
}

#[laravel::test]
async fn each_record_is_in_the_log_once(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let ids = [9_519_000_001, 9_519_000_002];
    let mut ciphertexts = Vec::new();
    for id in ids {
        ciphertexts.push(with_own_id(&office, id).await?);
    }

    let errors = Errors::default();
    // `tracing` decides once for each line of code whether anybody listens. When another test runs into this line first,
    // the answer can stay "nobody"; a listener that comes after the line is known asks again.
    report_unreadable("legal_cases", 9_519_000_003);
    let logger = tracing::subscriber::set_default(errors.clone());
    for _ in 0..3 {
        app.get("/erp/juridico/processos")
            .acting_as(&office.admin)
            .await
            .assert_ok()
            .assert_see(PLACEHOLDER);
    }
    drop(logger);

    let lines = errors.0.lock().expect("not poisoned").clone();
    for id in ids {
        let about: Vec<_> = lines.iter().filter(|line| line.contains(&id.to_string())).collect();
        assert_eq!(about.len(), 1, "{lines:?}");
        assert!(about[0].contains("legal_cases"), "{about:?}");
    }
    let log = lines.join("\n");
    assert!(ciphertexts.iter().all(|text| !log.contains(text)));
    Ok(())
}
