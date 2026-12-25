//! Whoever does the double check hears that the date itself is in question, on the page and in a notice (#519, ADR
//! 0097). The filer never hears it as a checker.

use app::models::deadline_portal::{PortalDate, add_alternate_trigger};
use app::models::{Deadline, FilingProof, User};
use app::services::deadline_workflow;
use app::services::notifications::events::notify_portal_date_kept;
use app::support::deadlines::{AlternateTrigger, TriggerKind};
use laravel::db::query;
use laravel::storage;
use laravel::testing::prelude::*;
use laravel::time::civil::date;

use super::support::{World, closure, counted, filed_by, flagged, notices, page, world};
use crate::common::members::member_with_permissions;

const CHECKER: [&str; 2] = ["law.cases.view", "law.deadlines.double_check"];
const BEFORE_THE_CHECK: &str = "confira a data antes de marcar o prazo como cumprido";

async fn told(user: &User, kind: &str) -> laravel::Result<String> {
    let id = user.id;
    assert_eq!(notices(user, kind).await?, 1, "{kind}");
    Ok(
        query!("SELECT body FROM in_app_notifications WHERE user_id = {id} AND kind = {kind}")
            .scalar::<String>()
            .await?
            .expect("a notice"),
    )
}

async fn portal_date_arrives(w: &World, deadline: &Deadline) -> laravel::Result<()> {
    let intimation = AlternateTrigger {
        kind: TriggerKind::Intimation,
        date: date(2026, 9, 3),
    };
    let PortalDate::Kept(kept, counted) = add_alternate_trigger(deadline, intimation, None).await? else {
        panic!("a filed deadline keeps its date");
    };
    assert_eq!(counted, Some(date(2026, 9, 25)));
    notify_portal_date_kept(&kept, &w.case, 1, counted).await?;
    Ok(())
}

/// Filed for 29/09; opened in the portal on Thu 03/09, the same act ends on Fri 25/09.
#[laravel::test]
async fn an_earlier_portal_date_is_shown_to_the_checker(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    storage::fake(app::config::filesystems::VAULT_DISK)?;
    let checker = member_with_permissions(&w.firm, &CHECKER).await?;
    let filed = filed_by(&w, counted(&app, &w, Some(&w.lawyer)).await?, &w.lawyer).await?;
    portal_date_arrives(&w, &filed).await?;

    app.get(page(&filed))
        .acting_as(&checker)
        .await
        .assert_inertia()
        .equals("abilities.check", true)
        .has_count("pending", 1)
        .equals("pending.0.kind", "portal_date")
        .equals("pending.0.fatal_deadline", "2026-09-25");
    for person in [&checker, &w.admin, &w.lawyer] {
        let body = told(person, "deadline_portal_kept").await?;
        assert!(body.contains("25/09/2026") && body.contains("29/09/2026"), "{body}");
    }
    Ok(())
}

#[laravel::test]
async fn an_open_review_is_shown_and_told_to_the_checker(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    storage::fake(app::config::filesystems::VAULT_DISK)?;
    let checker = member_with_permissions(&w.firm, &CHECKER).await?;
    let filed = filed_by(&w, counted(&app, &w, Some(&w.lawyer)).await?, &w.lawyer).await?;
    let review = flagged(&w, &filed).await?;
    closure(&w, date(2026, 9, 16)).await?;

    app.get(page(&filed))
        .acting_as(&checker)
        .await
        .assert_inertia()
        .has_count("pending", 2)
        .equals("pending.0.kind", "publication_changed")
        .equals(
            "pending.0.href",
            format!("/erp/juridico/prazos/revisoes-publicacao/{}", review.id),
        )
        .equals("pending.1.kind", "calendar_proposal")
        .equals("pending.1.fatal_deadline", "2026-09-30");
    for kind in ["publication_review", "calendar_proposal"] {
        for person in [&checker, &w.admin, &w.lawyer] {
            assert!(told(person, kind).await?.contains(BEFORE_THE_CHECK), "{kind}");
        }
    }
    Ok(())
}

/// The question was there before the filing: the notice of the filing says so, and the person who filed is no checker.
#[laravel::test]
async fn the_notice_of_a_filing_names_an_open_question(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    storage::fake(app::config::filesystems::VAULT_DISK)?;
    let checker = member_with_permissions(&w.firm, &CHECKER).await?;
    let deadline = counted(&app, &w, Some(&w.lawyer)).await?;
    flagged(&w, &deadline).await?;
    assert_eq!(
        notices(&checker, "publication_review").await?,
        0,
        "nothing to check yet"
    );

    let filed = filed_by(&w, deadline, &w.lawyer).await?;
    assert!(
        told(&checker, "deadline_filed")
            .await?
            .contains("Falta uma decisão sobre a data deste prazo")
    );
    let proof = FilingProof::latest_for(&filed).await?.expect("a proof");
    // It informs and does not block: the checker decides.
    deadline_workflow::approve(filed.clone(), &w.admin, Some(proof.id)).await?;
    app.get(page(&filed))
        .acting_as(&checker)
        .await
        .assert_inertia()
        .has_count("pending", 0);
    Ok(())
}
