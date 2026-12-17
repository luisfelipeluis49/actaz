//! Stagnation alerts (#31): the movement definition, thresholds and the daily job. Spec:
//! `docs/domain/stagnation-alerts.md`. HTTP pages and dismissals are in `tests/stagnation_alerts.rs`.

use app::jobs::DetectStagnation;
use app::models::{
    ActivityLog, Appointment, Deadline, ExpertExamination, Firm, Hearing, LegalCase, Publication, StagnationAlert,
    StagnationRule, Task, record_activity,
};
use app::services::stagnation::{self, SweepReport, last_movement_on};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, civil};
use serde_json::json;

/// "Now" for every test: 15:00 in São Paulo on 30/06/2026.
const NOW: &str = "2026-06-30T18:00:00Z";
/// Cases are registered long before, so their own creation is never the latest movement unless a test says so.
const CASE_CREATED: &str = "2026-01-05T15:00:00Z";

fn instant(text: &str) -> Timestamp {
    text.parse().expect("valid timestamp")
}

fn date(text: &str) -> civil::Date {
    text.parse().expect("valid date")
}

async fn demo_firm() -> laravel::Result<Firm> {
    Ok(Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm"))
}

async fn old_case(firm: &Firm, practice_area: Option<&str>) -> laravel::Result<LegalCase> {
    create!(LegalCase::factory() {
        firm_id: firm.id,
        practice_area: practice_area.map(ToString::to_string),
        created_at: instant(CASE_CREATED),
        updated_at: instant(CASE_CREATED),
    })
    .await
}

async fn movement(firm: &Firm, case: &LegalCase) -> laravel::Result<Option<civil::Date>> {
    last_movement_on(firm.id, case.id, instant(NOW)).await
}

async fn sweep_at(at: &str) -> laravel::Result<SweepReport> {
    stagnation::sweep(instant(at)).await
}

async fn alerts_for(case: &LegalCase) -> laravel::Result<Vec<StagnationAlert>> {
    StagnationAlert::query()
        .filter(StagnationAlert::legal_case_id.eq(case.id))
        .order_by(StagnationAlert::id.asc())
        .get()
        .await
}

mod movement;
mod thresholds;

async fn log_at(
    firm: &Firm,
    action: &str,
    subject_type: Option<&str>,
    subject_id: Option<i64>,
    metadata: serde_json::Value,
    at: Timestamp,
) -> laravel::Result<()> {
    let mut log = record_activity(Some(firm.id), None, action, subject_type, subject_id, metadata).await?;
    update!(log { created_at: at }).await?;
    Ok(())
}
