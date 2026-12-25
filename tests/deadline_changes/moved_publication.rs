//! A publication that goes to another case leaves its deadlines behind (#519): they stay with their dates, marked
//! until a person confirms them, and nothing says where the publication went.

use app::models::{ActivityLog, Deadline, LegalCase, Publication, PublicationDeadline};
use laravel::db::query;
use laravel::model::{create, update};
use laravel::storage;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::civil::date;
use serde_json::json;

use super::support::*;
use crate::common::members::member_with_permissions;

const WARNING_NOTICE: &str = "A publicação deste prazo foi movida para outro processo.";
const OTHER_TITLE: &str = "Inventário Reservado Zulmira";
const OTHER_NUMBER: &str = "0009999-12.2026.8.26.0100";

struct Scene {
    w: World,
    other: LegalCase,
    publication: Publication,
    deadline: Deadline,
}

/// A deadline of case A, made from a publication that is linked there, with the lawyer as responsible.
async fn scene(app: &Application) -> laravel::Result<Scene> {
    let w = world(app).await?;
    let other = create!(LegalCase::factory() {
        firm_id: w.firm.id,
        title: OTHER_TITLE,
        case_number: Some(OTHER_NUMBER.to_string()),
    })
    .await?;
    let publication = create!(Publication::factory() {
        firm_id: w.firm.id,
        legal_case_id: Some(w.case.id),
        availability_date: date(2026, 9, 4),
        status: "processed",
    })
    .await?;
    let deadline = counted(app, &w, Some(&w.lawyer)).await?;
    create!(PublicationDeadline {
        firm_id: w.firm.id,
        publication_id: publication.id,
        deadline_id: deadline.id,
    })
    .await?;
    Ok(Scene {
        w,
        other,
        publication,
        deadline,
    })
}

fn publication_page(s: &Scene) -> String {
    format!("/erp/juridico/publicacoes/{}", s.publication.id)
}

async fn move_to(app: &Application, s: &Scene, case_id: i64, seen: &[i64]) -> TestResponse {
    app.post(format!("{}/processo", publication_page(s)))
        .acting_as(&s.w.admin)
        .from(&publication_page(s))
        .json(json!({ "legal_case_id": case_id, "seen_deadlines": seen }))
        .await
}

async fn moved_away(app: &Application, s: &Scene) {
    move_to(app, s, s.other.id, &[s.deadline.id]).await.assert_redirect();
}

async fn marked(deadline: &Deadline) -> laravel::Result<bool> {
    deadline.has_moved_publication().await
}

async fn confirm(app: &Application, user: &app::models::User, deadline: &Deadline) -> TestResponse {
    app.post(format!("{}/publicacao-movida/conferencia", page(deadline)))
        .acting_as(user)
        .from(&page(deadline))
        .await
}

async fn told_of_the_move(user: &app::models::User) -> laravel::Result<Vec<String>> {
    let id = user.id;
    query!(
        "SELECT title || ' ' || body FROM in_app_notifications
         WHERE user_id = {id} AND kind = 'deadline_changed' AND body LIKE '%movida%' ORDER BY id"
    )
    .select_as::<(String,)>()
    .await
    .map(|rows| rows.into_iter().map(|(text,)| text).collect())
}

#[laravel::test]
async fn the_deadline_stays_as_it_was_and_the_responsible_person_is_told_once_per_move(
    app: Application,
) -> laravel::Result<()> {
    let s = scene(&app).await?;
    let before = Deadline::find_or_fail(s.deadline.id).await?;

    moved_away(&app, &s).await;

    let after = Deadline::find_or_fail(s.deadline.id).await?;
    assert_eq!(after.revision(), before.revision(), "no date or fact changed");
    assert_eq!(after.legal_case_id, s.w.case.id);
    assert!(after.cancelled_at.is_none());
    assert!(marked(&after).await?);
    assert_eq!(Publication::find_or_fail(s.publication.id).await?.status, "matched");
    let told = told_of_the_move(&s.w.lawyer).await?;
    assert_eq!(told.len(), 1);
    assert!(told[0].contains(WARNING_NOTICE), "{}", told[0]);
    assert!(
        !told[0].contains("Zulmira") && !told[0].contains("0009999"),
        "{}",
        told[0]
    );

    // The same case again is not a move.
    move_to(&app, &s, s.other.id, &[]).await.assert_redirect();
    assert_eq!(told_of_the_move(&s.w.lawyer).await?.len(), 1);
    Ok(())
}

#[laravel::test]
async fn the_page_and_the_list_warn_and_the_publication_is_one_click_away(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    moved_away(&app, &s).await;

    app.get(page(&s.deadline))
        .acting_as(&s.w.lawyer)
        .await
        .assert_inertia()
        .equals("moved_publication.warns", true)
        .equals("moved_publication.held_from_portal", false)
        .equals("moved_publication.can_confirm", true);
    app.get("/erp/juridico/prazos")
        .acting_as(&s.w.lawyer)
        .await
        .assert_inertia()
        .equals("deadlines.0.publication_moved", true);
    Ok(())
}

#[laravel::test]
async fn the_move_shows_before_it_is_saved_what_stays_behind(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;

    app.get(publication_page(&s))
        .acting_as(&s.w.admin)
        .await
        .assert_inertia()
        .has_count("open_deadlines", 1)
        .equals("open_deadlines.0.title", "Contestação")
        .equals("open_deadlines.0.fatal_deadline", "2026-09-29")
        .equals("open_deadlines.0.assignee_name", s.w.lawyer.name.clone())
        .equals("open_deadlines.0.client_sees", false);

    // A page that did not show it, such as one opened before the deadline was made, moves nothing.
    move_to(&app, &s, s.other.id, &[])
        .await
        .assert_invalid_messages(&[("legal_case_id", "Confira a lista e vincule de novo.")]);
    let publication = Publication::find_or_fail(s.publication.id).await?;
    assert_eq!(publication.legal_case_id, Some(s.w.case.id));
    assert!(!marked(&s.deadline).await?);
    Ok(())
}

#[laravel::test]
async fn confirming_clears_the_warning_and_is_logged_and_the_next_move_asks_again(
    app: Application,
) -> laravel::Result<()> {
    let s = scene(&app).await?;
    moved_away(&app, &s).await;

    confirm(&app, &s.w.lawyer, &s.deadline)
        .await
        .assert_redirect_to(page(&s.deadline));

    assert!(!marked(&s.deadline).await?);
    let log = ActivityLog::query()
        .filter(ActivityLog::action.eq("deadline.moved_publication_checked"))
        .first()
        .await?
        .expect("logged");
    assert_eq!(log.user_id, Some(s.w.lawyer.id));
    assert_eq!(log.subject_id, Some(s.deadline.id));
    confirm(&app, &s.w.lawyer, &s.deadline)
        .await
        .assert_invalid_messages(&[("workflow", "Não há conferência pendente")]);

    let third = create!(LegalCase::factory() { firm_id: s.w.firm.id, title: "Terceiro" }).await?;
    move_to(&app, &s, third.id, &[s.deadline.id]).await.assert_redirect();
    assert!(marked(&s.deadline).await?);
    assert_eq!(told_of_the_move(&s.w.lawyer).await?.len(), 2);
    Ok(())
}

#[laravel::test]
async fn a_publication_that_comes_back_clears_the_warning(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    moved_away(&app, &s).await;

    move_to(&app, &s, s.w.case.id, &[]).await.assert_redirect();

    assert!(!marked(&s.deadline).await?);
    assert_eq!(Publication::find_or_fail(s.publication.id).await?.status, "processed");
    Ok(())
}

#[laravel::test]
async fn filing_ends_the_warning_and_a_returned_filing_brings_it_back(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    storage::fake(app::config::filesystems::VAULT_DISK)?;
    moved_away(&app, &s).await;

    let deadline = Deadline::find_or_fail(s.deadline.id).await?;
    let filed = filed_by(&s.w, deadline, &s.w.lawyer).await?;
    app.get(page(&filed))
        .acting_as(&s.w.lawyer)
        .await
        .assert_inertia()
        .equals("moved_publication", serde_json::Value::Null);
    app.get("/erp/juridico/prazos")
        .acting_as(&s.w.lawyer)
        .await
        .assert_inertia()
        .equals("deadlines.0.publication_moved", false);

    let reason = "Protocolo errado.".to_string();
    let proof = app::models::FilingProof::all_for(&filed)
        .await?
        .first()
        .map(|proof| proof.id);
    let returned = app::services::deadline_workflow::return_to_work(filed, &s.w.admin, proof, reason).await?;
    app.get(page(&returned))
        .acting_as(&s.w.lawyer)
        .await
        .assert_inertia()
        .equals("moved_publication.warns", true);

    cancel(&app, &s.w.admin, &returned).await.assert_redirect();
    app.get(page(&returned))
        .acting_as(&s.w.lawyer)
        .await
        .assert_inertia()
        .equals("moved_publication", serde_json::Value::Null);
    Ok(())
}

/// The publication now sits on a sealed case: whoever sees only the deadline learns that it moved, and nothing else.
#[laravel::test]
async fn a_person_who_may_not_see_the_new_case_learns_nothing_of_it(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    let mut sealed = LegalCase::find_or_fail(s.other.id).await?;
    sealed.seal(s.w.admin.id).await?;
    moved_away(&app, &s).await;

    let response = app.get(page(&s.deadline)).acting_as(&s.w.lawyer).await;
    response
        .assert_inertia()
        .equals("moved_publication.warns", true)
        .equals("moved_publication.publication_href", serde_json::Value::Null);
    let shown = response.text();
    assert!(!shown.contains("Zulmira") && !shown.contains("0009999"), "{shown}");
    let list = app.get("/erp/juridico/prazos").acting_as(&s.w.lawyer).await.text();
    assert!(!list.contains("Zulmira") && !list.contains("0009999"), "{list}");
    let told = told_of_the_move(&s.w.lawyer).await?.join(" ");
    assert!(!told.contains("Zulmira") && !told.contains("0009999"), "{told}");
    app.get(publication_page(&s))
        .acting_as(&s.w.lawyer)
        .await
        .assert_status(404);
    let logged = ActivityLog::query()
        .filter(ActivityLog::action.eq("deadline.publication_moved"))
        .first()
        .await?
        .expect("logged");
    assert_eq!(logged.metadata["legal_case_id"], json!(s.w.case.id));
    Ok(())
}

/// The other direction: the publication left a sealed case, and its new readers do not see the deadline that stayed.
#[laravel::test]
async fn the_publication_does_not_show_a_deadline_of_a_case_its_reader_may_not_see(
    app: Application,
) -> laravel::Result<()> {
    let s = scene(&app).await?;
    let mut left = LegalCase::find_or_fail(s.w.case.id).await?;
    left.seal(s.w.admin.id).await?;
    moved_away(&app, &s).await;
    let mut deadline = Deadline::find_or_fail(s.deadline.id).await?;
    update!(deadline {
        title: "Contestação de Zuleide".to_string()
    })
    .await?;
    let publisher = member_with_permissions(&s.w.firm, &["law.publications.view", "law.publications.manage"]).await?;

    let response = app.get(publication_page(&s)).acting_as(&publisher).await;

    response
        .assert_inertia()
        .has_count("deadlines", 0)
        .has_count("open_deadlines", 0);
    assert!(!response.text().contains("Zuleide"));
    app.get(publication_page(&s))
        .acting_as(&s.w.admin)
        .await
        .assert_inertia()
        .equals("deadlines.0.on_another_case", true);
    Ok(())
}

#[laravel::test]
async fn another_firm_gets_a_404(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    moved_away(&app, &s).await;
    let outsider = outsider().await?;

    confirm(&app, &outsider, &s.deadline).await.assert_status(404);
    move_to_as(&app, &s, &outsider).await.assert_status(404);
    assert!(marked(&s.deadline).await?);
    Ok(())
}

async fn move_to_as(app: &Application, s: &Scene, user: &app::models::User) -> TestResponse {
    app.post(format!("{}/processo", publication_page(s)))
        .acting_as(user)
        .json(json!({ "legal_case_id": s.w.case.id }))
        .await
}

/// The administrator of another firm.
async fn outsider() -> laravel::Result<app::models::User> {
    let firm = create!(app::models::Firm::factory() { name: "Outro Escritório", slug: "outro-escritorio" }).await?;
    let profile = crate::common::members::seeded_profile("Administrator").await?;
    let user = app::models::User::factory().create().await?;
    crate::common::members::add_member(&firm, &user, profile.id).await?;
    Ok(user)
}
