//! Citations that still wait for the final legal review keep their `TODO(legal)` pointer in the database, and no page
//! shows it (#426).

use super::support::{World, deadline_form, world};
use app::models::{CalendarEntry, Deadline};
use app::support::legal_notes::shown_citation;
use laravel::testing::prelude::*;

const POINTER: &str = "TODO(legal)";

/// How the Data Magna of 09/07/2026 on the TJSP calendar ends: its law, Lei Estadual SP 9.497/1997, is still to be
/// confirmed (docs/domain/court-calendar.md, L11). A page escapes the slash, so the number of the law is left out.
const SHOWN: &str = "1997 (a confirmar)";

/// The page or answer says the citation is to be confirmed, in words.
async fn assert_reads_in_words(app: &Application, w: &World, path: &str) {
    let answer = app.get(path).acting_as(&w.admin_a).await;
    answer.assert_ok();
    let body = answer.text();
    assert!(!body.contains(POINTER), "{path} shows the internal pointer");
    assert!(body.contains(SHOWN), "{path} does not show the citation");
}

/// A deadline of case A counted over the Data Magna, stored through the form.
async fn store_deadline(app: &Application, w: &World) -> laravel::Result<Deadline> {
    let mut form = deadline_form(w.case_a.id, w.admin_a.id);
    form.retain(|(key, _)| !["trigger_kind", "trigger_date", "length"].contains(key));
    form.extend([
        ("trigger_kind", "publication".to_string()),
        ("trigger_date", "2026-07-06".to_string()),
        ("length", "5".to_string()),
    ]);
    app.post("/erp/juridico/prazos")
        .acting_as(&w.admin_a)
        .form(form)
        .await
        .assert_redirect();
    let stored = Deadline::query().filter(Deadline::legal_case_id.eq(w.case_a.id));
    Ok(stored.first().await?.expect("the stored deadline"))
}

#[laravel::test]
async fn pages_say_a_confirmar_and_the_stored_calculation_keeps_the_pointer(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    // Publication Mon 06/07/2026 → 7, 8, 13, 14 and 15/07 (Art. 224 §3º and Art. 219 CPC). 09/07 (Data Magna) and
    // 10/07 (no court hours) are not counted: Provimento CSM 2.813/2025.
    let query = "kind=procedural&trigger_kind=publication&trigger_date=2026-07-06&length=5&unit=business_days";
    let preview = format!("/erp/juridico/prazos/calculo?legal_case_id={}&{query}", w.case_a.id);
    app.get(&preview)
        .acting_as(&w.admin_a)
        .await
        .assert_json_path("calculation.fatal_date", "2026-07-15");

    let deadline = store_deadline(&app, &w).await?;
    let stored = deadline.calculation.expect("its calculation").to_string();
    assert!(stored.contains(POINTER), "the pointer stays for the legal review");

    let details = format!("/erp/juridico/prazos/{}", deadline.id);
    let calendar = "/erp/juridico/calendario?year=2026";
    for path in [preview.as_str(), "/erp/juridico/prazos", details.as_str(), calendar] {
        assert_reads_in_words(&app, &w, path).await;
    }
    Ok(())
}

#[laravel::test]
async fn every_seeded_citation_reads_in_words(_: Application) -> laravel::Result<()> {
    let entries = CalendarEntry::query().get().await?;
    let pending: Vec<_> = entries
        .iter()
        .filter(|entry| entry.legal_basis.contains(POINTER))
        .collect();
    assert!(pending.len() > 50, "the seeded calendars hold citations to confirm");
    for entry in pending {
        let shown = shown_citation(&entry.legal_basis);
        assert!(!shown.contains("TODO") && shown.contains("a confirmar"), "{shown}");
        assert_eq!(shown.matches('(').count(), shown.matches(')').count(), "{shown}");
    }
    Ok(())
}
