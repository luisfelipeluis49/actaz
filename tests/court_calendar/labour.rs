//! A calculation stored before the CLT citations (#429) is never rewritten, and the new rule version alone proposes
//! no recalculation: only a calendar change that moves the fatal date does.

use super::*;
use laravel::model::update;
use serde_json::{Value, json};

async fn seeded_trt2() -> laravel::Result<Court> {
    Ok(Court::query()
        .filter(Court::segment.eq(5) & Court::tribunal_code.eq(2))
        .first()
        .await?
        .expect("seeded TRT2"))
}

/// Puts the stored calculation back to how the previous rule version wrote it.
async fn age(deadline: &Deadline) -> laravel::Result<Value> {
    let mut old = deadline.calculation.clone().expect("calculation");
    old["rule_version"] = json!("2026-12-22.1");
    for step in old["trail"].as_array_mut().expect("trail") {
        if step["kind"] == "counted" {
            step["legal_basis"] = json!("Art. 219 CPC");
        }
    }
    let mut stored = Deadline::find_or_fail(deadline.id).await?;
    update!(stored {
        calculation: Some(old.clone()),
    })
    .await?;
    Ok(old)
}

/// Reduced hours in the middle of the count are recalculated but move no date (Art. 224 §1º only moves a start or an
/// end day), so the old trail stays and nothing waits for review.
#[laravel::test]
async fn the_new_rule_version_alone_proposes_no_recalculation(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let mut payload = deadline_payload(w.case_a.id);
    payload["court_ref"] = json!("5.02");
    app.post("/erp/juridico/prazos")
        .acting_as(&w.admin_a)
        .json(payload)
        .await
        .assert_redirect();
    let deadline = deadline_of(w.case_a.id).await?;
    let old = age(&deadline).await?;

    let court_id = seeded_trt2().await?.id;
    let mut entry = holiday_payload(&w);
    entry["court_id"] = json!(court_id);
    entry["entry_type"] = json!("partial_hours");
    entry["starts_time"] = json!("13:00");
    add_entry(&app, &w, entry).await;

    let after = deadline_of(w.case_a.id).await?;
    assert_eq!(after.fatal_deadline, deadline.fatal_deadline);
    assert_eq!(after.calculation, Some(old));
    assert_eq!(DeadlineReview::query().count().await?, 0);

    // The control: a closure on another day of the same count does move the date, so the deadline is reached.
    let mut closure = holiday_payload(&w);
    closure["court_id"] = json!(court_id);
    closure["starts_on"] = json!("2026-09-16");
    closure["ends_on"] = json!("2026-09-16");
    add_entry(&app, &w, closure).await;

    assert_eq!(DeadlineReview::query().count().await?, 1);
    assert_eq!(deadline_of(w.case_a.id).await?.calculation, after.calculation);
    Ok(())
}

async fn add_entry(app: &Application, w: &World, entry: Value) {
    app.post("/erp/juridico/calendario")
        .acting_as(&w.admin_a)
        .json(entry)
        .await
        .assert_redirect();
}
