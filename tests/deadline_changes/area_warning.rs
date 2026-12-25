//! A civil count in a criminal case keeps its warning whenever the deadline is counted again (#519): a changed
//! publication, a changed calendar and a second date from a portal.

use app::models::Deadline;
use app::models::deadline_portal::{PortalDate, add_alternate_trigger};
use app::support::deadlines::{AlternateTrigger, TriggerKind};
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel::time::civil::date;
use serde_json::Value;

use super::publication_decisions::{decide, path, recalculate};
use super::support::{World, closure, counted, flagged, proposals, with, world};

/// 15 business days in a criminal case, fatal Tue 29/09/2026.
async fn civil_in_criminal(app: &Application, w: &World) -> laravel::Result<Deadline> {
    let mut case = w.case.clone();
    update!(case {
        practice_area: Some("direito-penal".to_string())
    })
    .await?;
    let deadline = counted(app, w, None).await?;
    assert!(warned(&stored(&deadline)));
    Ok(deadline)
}

fn stored(deadline: &Deadline) -> Value {
    deadline.calculation.clone().expect("a stored count")
}

fn warned(calculation: &Value) -> bool {
    calculation["warnings"]
        .as_array()
        .is_some_and(|all| all.iter().any(|w| w["code"] == "kind_against_area"))
}

#[laravel::test]
async fn a_changed_publication_keeps_it(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let deadline = civil_in_criminal(&app, &w).await?;
    let review = flagged(&w, &deadline).await?;
    let shown: Value = app
        .get(format!("{}/calculo?trigger_date=2026-09-04", path(&review)))
        .acting_as(&w.admin)
        .await
        .json();
    assert!(warned(&shown["calculation"]), "the preview");

    let form = with(recalculate(), "seen_revision", &deadline.revision());
    decide(&app, &w.admin, &review, form)
        .await
        .assert_redirect_to(path(&review));
    assert!(warned(&stored(&Deadline::find_or_fail(deadline.id).await?)));
    Ok(())
}

/// Wed 16/09/2026 is inside the count: one day later.
#[laravel::test]
async fn a_changed_calendar_keeps_it(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let deadline = civil_in_criminal(&app, &w).await?;
    closure(&w, date(2026, 9, 16)).await?;
    let proposed = &proposals(&deadline).await?[0];
    assert!(warned(&proposed.proposed_calculation), "the proposal");
    app.post(format!("/erp/juridico/prazos/revisoes/{}/aceite", proposed.id))
        .acting_as(&w.admin)
        .await
        .assert_redirect();
    let accepted = Deadline::find_or_fail(deadline.id).await?;
    assert_eq!(accepted.fatal_deadline, date(2026, 9, 30));
    assert!(warned(&stored(&accepted)));
    Ok(())
}

/// Read in the portal on Thu 03/09/2026: 04, 08 to 11, 14 to 18, 21 to 25/09, earlier than by the gazette.
#[laravel::test]
async fn a_date_from_the_portal_keeps_it(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let deadline = civil_in_criminal(&app, &w).await?;
    let portal = AlternateTrigger {
        kind: TriggerKind::Intimation,
        date: date(2026, 9, 3),
    };
    let PortalDate::Applied(now) = add_alternate_trigger(&deadline, portal, None).await? else {
        panic!("the earlier date is applied");
    };
    assert_eq!(now.fatal_deadline, date(2026, 9, 25));
    assert!(warned(&stored(&now)));
    Ok(())
}
