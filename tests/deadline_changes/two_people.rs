//! Two people on one deadline: a page opened before a change decides nothing, and every step of the work reads the
//! deadline again (#519, ADR 0097).

use app::models::deadline_workflow::WorkflowStatus;
use app::models::{Deadline, FilingProof, Firm, FirmUser, User};
use app::services::deadline_workflow;
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel::time::civil::date;

use super::support::{
    cancel, correct, correction, counted, facts, filed_by, history, new_date, page, proof, set_date, with, world,
};
use crate::common::members::seeded_profile;

async fn now(deadline: &Deadline) -> laravel::Result<Deadline> {
    Deadline::find_or_fail(deadline.id).await
}

#[laravel::test]
async fn an_old_form_is_refused_however_often_it_is_sent(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let deadline = counted(&app, &w, None).await?;
    let opened_on = deadline.revision();
    set_date(&app, &w.admin, &deadline, new_date())
        .await
        .assert_redirect_to(page(&deadline));

    // The page keeps the revision it was opened on, so the second press is refused as the first one was.
    for _ in 0..2 {
        correct(
            &app,
            &w.admin,
            &deadline,
            with(correction(&w), "seen_revision", &opened_on),
        )
        .await
        .assert_invalid_messages(&[("workflow", "Este prazo mudou enquanto você preenchia")]);
        app.post(format!("{}/cancelamento", page(&deadline)))
            .acting_as(&w.admin)
            .from(&page(&deadline))
            .form([
                ("reason", "Prazo lançado em duplicidade."),
                ("seen_revision", opened_on.as_str()),
            ])
            .await
            .assert_invalid(&["workflow"]);
    }
    let kept = now(&deadline).await?;
    assert_eq!((kept.fatal_deadline, kept.cancelled_at), (date(2026, 10, 9), None));
    assert_eq!(history(&deadline).await?.len(), 1);
    Ok(())
}

#[laravel::test]
async fn new_facts_with_the_same_date_make_a_form_old_too(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let deadline = counted(&app, &w, None).await?;
    let opened_on = deadline.revision();
    // The same act counted from its publication, Tue 08/09: another fact, the same fatal date.
    let by_publication = [
        ("trigger_kind", "publication"),
        ("trigger_date", "2026-09-08"),
        ("length", "15"),
        ("confirmed_fatal_deadline", "2026-09-29"),
    ]
    .into_iter()
    .fold(correction(&w), |form, (field, value)| with(form, field, value));
    correct(&app, &w.admin, &deadline, by_publication)
        .await
        .assert_redirect_to(page(&deadline));
    assert_eq!(now(&deadline).await?.fatal_deadline, deadline.fatal_deadline);

    set_date(&app, &w.admin, &deadline, with(new_date(), "seen_revision", &opened_on))
        .await
        .assert_invalid(&["workflow"]);
    assert_eq!(now(&deadline).await?.fatal_deadline, deadline.fatal_deadline);
    Ok(())
}

#[laravel::test]
async fn nothing_happens_to_a_deadline_cancelled_meanwhile(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    storage::fake(app::config::filesystems::VAULT_DISK)?;
    let seen = counted(&app, &w, Some(&w.lawyer)).await?;
    cancel(&app, &w.admin, &seen).await.assert_redirect_to(page(&seen));

    // `seen` is what the other person's request read before the cancellation.
    assert!(deadline_workflow::start(seen.clone(), &w.lawyer).await.is_err());
    assert!(
        deadline_workflow::assign(seen.clone(), &w.case, &w.admin, w.admin.id, false)
            .await
            .is_err()
    );
    let mut working = seen.clone();
    working.workflow_status = Some(WorkflowStatus::InProgress);
    assert!(
        deadline_workflow::file(working, &w.case, &w.lawyer, proof("2026-09-01T12:00:00Z")?)
            .await
            .is_err()
    );
    let stored = now(&seen).await?;
    assert_eq!(
        (stored.workflow(), stored.assignee_id),
        (WorkflowStatus::Assigned, Some(w.lawyer.id))
    );
    assert!(
        FilingProof::latest_for(&seen).await?.is_none(),
        "a refused filing leaves no proof"
    );
    Ok(())
}

#[laravel::test]
async fn a_filed_deadline_is_not_started_or_given_away_by_an_old_page(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    storage::fake(app::config::filesystems::VAULT_DISK)?;
    let seen = counted(&app, &w, Some(&w.lawyer)).await?;
    let working = deadline_workflow::start(seen.clone(), &w.lawyer).await?;
    deadline_workflow::file(working.clone(), &w.case, &w.lawyer, proof("2026-09-01T12:00:00Z")?).await?;

    assert!(deadline_workflow::start(seen.clone(), &w.lawyer).await.is_err());
    assert!(
        deadline_workflow::assign(seen.clone(), &w.case, &w.admin, w.admin.id, false)
            .await
            .is_err()
    );
    assert!(
        deadline_workflow::file(working, &w.case, &w.lawyer, proof("2026-09-01T13:00:00Z")?)
            .await
            .is_err(),
        "the second press of the same button"
    );
    assert_eq!(now(&seen).await?.workflow(), WorkflowStatus::Filed);
    assert_eq!(
        FilingProof::query()
            .filter(FilingProof::deadline_id.eq(seen.id))
            .count()
            .await?,
        1
    );
    Ok(())
}

#[laravel::test]
async fn late_is_judged_by_the_date_in_force(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    storage::fake(app::config::filesystems::VAULT_DISK)?;
    let deadline = counted(&app, &w, Some(&w.lawyer)).await?;
    let seen = deadline_workflow::start(deadline.clone(), &w.lawyer).await?;
    // The judge gives until 09/10 while the lawyer has the page of the 29/09 deadline open.
    set_date(&app, &w.admin, &deadline, new_date())
        .await
        .assert_redirect_to(page(&deadline));

    app.travel_to("2026-10-05T15:00:00Z".parse::<Timestamp>()?);
    let filing = deadline_workflow::file(seen, &w.case, &w.lawyer, proof("2026-10-05T14:00:00Z")?).await?;
    assert!(!filing.late);
    assert_eq!(filing.deadline.fatal_deadline, date(2026, 10, 9));
    Ok(())
}

/// The administrator of another firm.
async fn stranger() -> laravel::Result<User> {
    let firm = create!(Firm::factory() {}).await?;
    let user = create!(User::factory() {}).await?;
    create!(FirmUser {
        firm_id: firm.id,
        user_id: user.id,
        profile_id: seeded_profile("Administrator").await?.id,
        active: true,
    })
    .await?;
    Ok(user)
}

#[laravel::test]
async fn another_firm_finds_none_of_the_pages(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let deadline = counted(&app, &w, None).await?;
    let other = stranger().await?;
    for path in [
        page(&deadline),
        format!("{}/correcao", page(&deadline)),
        format!(
            "{}/data?fatal_deadline=2026-10-09&basis=other&soft_offset_days=2",
            page(&deadline)
        ),
        format!("/erp/juridico/prazos/responsaveis?legal_case_id={}", w.case.id),
        format!("/erp/juridico/prazos/novo?processo={}", w.case.id),
    ] {
        app.get(&path).acting_as(&other).await.assert_not_found();
    }
    correct(&app, &other, &deadline, correction(&w))
        .await
        .assert_not_found();
    set_date(&app, &other, &deadline, new_date()).await.assert_not_found();
    cancel(&app, &other, &deadline).await.assert_not_found();
    app.post("/erp/juridico/prazos")
        .acting_as(&other)
        .from("/erp/juridico/prazos/novo")
        .form(facts(w.case.id))
        .await
        .assert_not_found();
    let stored = now(&deadline).await?;
    assert_eq!(stored.revision(), deadline.revision());
    assert!(stored.cancelled_at.is_none());
    assert!(history(&deadline).await?.is_empty());
    Ok(())
}

async fn newest_proof(deadline: &Deadline) -> laravel::Result<i64> {
    Ok(FilingProof::latest_for(deadline).await?.expect("a proof").id)
}

/// The page of a second reviewer still shows the first proof, which was returned; a second one was filed since.
#[laravel::test]
async fn a_returned_filing_is_checked_on_its_newest_proof_only(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    storage::fake(app::config::filesystems::VAULT_DISK)?;
    let filed = filed_by(&w, counted(&app, &w, Some(&w.lawyer)).await?, &w.lawyer).await?;
    let first = newest_proof(&filed).await?;
    let reason = || "O recibo é de outro processo.".to_string();
    let returned = deadline_workflow::return_to_work(filed, &w.admin, Some(first), reason()).await?;
    let again = deadline_workflow::file(returned, &w.case, &w.lawyer, proof("2026-09-01T13:00:00Z")?).await?;
    let second = newest_proof(&again.deadline).await?;
    assert_ne!(first, second);

    let changed = [("workflow", "O comprovante deste prazo mudou")];
    for old in [Some(first.to_string()), None] {
        let on_screen = |mut form: Vec<(&'static str, String)>| {
            form.extend(old.clone().map(|id| ("proof_id", id)));
            form
        };
        for (action, form) in [
            ("conclusao", on_screen(vec![("proof_matches", "1".to_string())])),
            ("devolucao", on_screen(vec![("reason", reason())])),
        ] {
            app.post(format!("{}/{action}", page(&again.deadline)))
                .acting_as(&w.admin)
                .from(&page(&again.deadline))
                .form(form)
                .await
                .assert_invalid_messages(&changed);
        }
    }
    let waiting = now(&again.deadline).await?;
    assert_eq!(
        (waiting.workflow(), waiting.completed_at),
        (WorkflowStatus::Filed, None)
    );
    assert_eq!(FilingProof::find_or_fail(second).await?.review_status, None);

    let done = deadline_workflow::approve(waiting, &w.admin, Some(second)).await?;
    assert!(done.completed_at.is_some());
    Ok(())
}
