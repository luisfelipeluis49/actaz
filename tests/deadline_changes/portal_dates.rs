//! A portal date of the same act (#103 F3) moves a deadline earlier or not at all, and an old proposal of the calendar
//! is counted again before it is applied (#519, ADR 0097).
//!
//! Counted by hand, 15 business days in September 2026 (Mon 07/09 is a national holiday): available Fri 04/09, so
//! published Tue 08/09 and fatal Tue 29/09; opened in the portal Thu 03/09, fatal Fri 25/09.

use app::models::deadline_portal::{PortalDate, add_alternate_trigger};
use app::models::deadline_workflow::WorkflowStatus;
use app::models::{Deadline, DeadlineChangeKind, DeadlineReview};
use app::services::deadline_pending::pending_decisions;
use app::support::deadlines::{AlternateTrigger, TriggerKind};
use laravel::model::update;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::civil::{Date, date};

use super::support::{World, closure, counted, history, proposals, world};

async fn now(deadline: &Deadline) -> laravel::Result<Deadline> {
    Deadline::find_or_fail(deadline.id).await
}

async fn opened_in_the_portal(deadline: &Deadline, day: Date) -> laravel::Result<PortalDate> {
    let intimation = AlternateTrigger {
        kind: TriggerKind::Intimation,
        date: day,
    };
    add_alternate_trigger(&now(deadline).await?, intimation, None).await
}

async fn put(deadline: &Deadline, status: WorkflowStatus) -> laravel::Result<()> {
    let mut deadline = now(deadline).await?;
    update!(deadline {
        workflow_status: Some(status)
    })
    .await
}

async fn decide(app: &Application, w: &World, proposal: &DeadlineReview, action: &str) -> TestResponse {
    app.post(format!("/erp/juridico/prazos/revisoes/{}/{action}", proposal.id))
        .acting_as(&w.admin)
        .from("/erp/juridico/prazos")
        .await
}

/// Wed 16/09 is closed: one business day fewer, so the calendar proposes Wed 30/09.
async fn proposal(w: &World, deadline: &Deadline) -> laravel::Result<DeadlineReview> {
    closure(w, date(2026, 9, 16)).await?;
    let mut all = proposals(deadline).await?;
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].proposed_fatal_deadline, date(2026, 9, 30));
    Ok(all.remove(0))
}

#[laravel::test]
async fn an_earlier_portal_date_moves_an_open_deadline(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let deadline = counted(&app, &w, None).await?;
    let moved = opened_in_the_portal(&deadline, date(2026, 9, 3)).await?;
    assert!(matches!(moved, PortalDate::Applied(_)));
    assert_eq!(now(&deadline).await?.fatal_deadline, date(2026, 9, 25));
    Ok(())
}

#[laravel::test]
async fn a_portal_date_never_gives_more_time(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let deadline = counted(&app, &w, None).await?;
    let proposal = proposal(&w, &deadline).await?;
    // The lawyer keeps the earlier date.
    decide(&app, &w, &proposal, "descarte").await.assert_redirect();

    // Opened Thu 10/09, which alone counts to Fri 02/10; the earlier channel, the gazette, counts to 30/09.
    let kept = opened_in_the_portal(&deadline, date(2026, 9, 10)).await?;
    let PortalDate::Kept(_, counted_now) = kept else {
        panic!("the date in force stays and a person hears of it");
    };
    assert_eq!(counted_now, Some(date(2026, 9, 30)));
    let stored = now(&deadline).await?;
    assert_eq!(
        (stored.fatal_deadline, stored.soft_deadline),
        (deadline.fatal_deadline, deadline.soft_deadline)
    );
    assert_eq!(stored.fatal_deadline, date(2026, 9, 29));
    assert_eq!(
        stored.alternate_trigger_date,
        Some(date(2026, 9, 10)),
        "the fact is kept"
    );
    assert_eq!(history(&deadline).await?[0].kind, DeadlineChangeKind::PortalAdded);
    assert!(
        pending_decisions(&stored).await?.is_empty(),
        "the date in force is the safe one"
    );
    Ok(())
}

#[laravel::test]
async fn an_outdated_proposal_is_not_accepted(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let deadline = counted(&app, &w, None).await?;
    let proposal = proposal(&w, &deadline).await?;
    put(&deadline, WorkflowStatus::Filed).await?;
    // Opened Fri 04/09, so 08/09 is the first day: with 16/09 closed the 15th is Tue 29/09, not 30/09.
    let kept = opened_in_the_portal(&deadline, date(2026, 9, 4)).await?;
    assert!(matches!(kept, PortalDate::Kept(_, Some(day)) if day == date(2026, 9, 29)));
    put(&deadline, WorkflowStatus::InProgress).await?;

    decide(&app, &w, &proposal, "aceite")
        .await
        .assert_invalid_messages(&[("review", "A contagem deste prazo mudou depois desta proposta")]);
    assert_eq!(now(&deadline).await?.fatal_deadline, date(2026, 9, 29));
    assert_eq!(DeadlineReview::find_or_fail(proposal.id).await?.status, "pending");
    decide(&app, &w, &proposal, "descarte").await.assert_redirect();
    Ok(())
}

#[laravel::test]
async fn a_proposal_that_still_counts_the_same_is_accepted(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let deadline = counted(&app, &w, None).await?;
    let proposal = proposal(&w, &deadline).await?;
    decide(&app, &w, &proposal, "aceite").await.assert_redirect();
    let accepted = now(&deadline).await?;
    assert_eq!(
        (accepted.fatal_deadline, accepted.soft_deadline),
        (proposal.proposed_fatal_deadline, proposal.proposed_soft_deadline)
    );
    Ok(())
}
