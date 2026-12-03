//! Cancelled or changed publications and their derived deadlines (#91): the import flags open deadlines, and a
//! lawyer keeps, recalculates or cancels each one. State machine, idempotency, permissions, sealed cases and tenant
//! isolation. Uses the fake source with the synthetic fixtures in `tests/fixtures/djen`; no HTTP to DJEN.

use std::cell::RefCell;

use app::models::publication_review::{KIND_CANCELLED, KIND_CHANGED};
use app::models::{
    ActivityLog, Deadline, DeadlineReview, Firm, FirmUser, LegalCase, MemberOabRegistration, Profile, Publication,
    PublicationDeadline, PublicationReview, User,
};
use app::seeders;
use app::services::publications::FakePublicationSource;
use app::services::publications::import::{ImportPlan, import_for_firm};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::civil::{Date, date};
use serde_json::Value;

const PAGE: &str = include_str!("fixtures/djen/comunicacao.json");
const CANCELLED: &str = include_str!("fixtures/djen/cancelled_item.json");
const CASE_NUMBER: &str = "1000123-35.2024.8.26.0100";
const SOURCE_ID: &str = "900000001";

struct World {
    firm_a: Firm,
    admin_a: User,
    case_a: LegalCase,
    publication: Publication,
    deadline: Deadline,
    admin_b: User,
}

async fn user(email: &str) -> laravel::Result<User> {
    Ok(User::query()
        .filter(User::email.eq(email))
        .first()
        .await?
        .expect("seeded user"))
}

/// Firm A imports the matched fixture item and creates a deadline from it through the publication inbox.
async fn world(app: &Application) -> laravel::Result<World> {
    app.seed(seeders::database).await;

    let firm_a = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm");
    let admin_a = user("admin@gammarogoncalves.com.br").await?;
    let case_a = create!(LegalCase::factory() {
        firm_id: firm_a.id,
        title: "Ação de Cobrança A",
        case_number: Some(CASE_NUMBER.to_string()),
    })
    .await?;
    create!(MemberOabRegistration::factory() {
        firm_id: firm_a.id,
        user_id: admin_a.id,
        number: "999001",
        state: "SP",
    })
    .await?;

    import(firm_a.id, vec![original()]).await?;
    let imported = stored(firm_a.id).await?;

    app.post(format!("/erp/juridico/publicacoes/{}/prazos", imported.id))
        .acting_as(&admin_a)
        .form([
            ("title", "Contestação".to_string()),
            ("kind", "procedural".to_string()),
            ("length", "15".to_string()),
            ("unit", "business_days".to_string()),
            ("assignee_id", admin_a.id.to_string()),
            ("soft_offset_days", "2".to_string()),
        ])
        .await
        .assert_redirect();
    let link = PublicationDeadline::query()
        .filter(PublicationDeadline::publication_id.eq(imported.id))
        .first()
        .await?
        .expect("deadline linked to the publication");
    let deadline = Deadline::find_or_fail(link.deadline_id).await?;

    let firm_b = create!(Firm::factory() {
        name: "Outro Escritório",
        slug: "outro-escritorio",
    })
    .await?;
    let admin_b = create!(User::factory() { email: "admin-b@outro.com.br" }).await?;
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: admin_b.id,
        profile_id: profile("Administrator").await?.id,
        active: true,
    })
    .await?;

    let publication = stored(firm_a.id).await?;
    Ok(World {
        firm_a,
        admin_a,
        case_a,
        publication,
        deadline,
        admin_b,
    })
}

async fn profile(name: &str) -> laravel::Result<Profile> {
    Ok(Profile::query()
        .filter(Profile::name.eq(name))
        .first()
        .await?
        .expect("profile"))
}

fn original() -> Value {
    let page: Value = serde_json::from_str(PAGE).expect("fixture");
    page["items"]
        .as_array()
        .and_then(|items| items.iter().find(|i| i["id"] == 900000001).cloned())
        .expect("matched item")
}

fn cancelled() -> Value {
    serde_json::from_str(CANCELLED).expect("fixture")
}

/// The same communication with corrected text and a new availability date.
fn changed() -> Value {
    let mut item = original();
    item["texto"] = Value::from("<p>Intimação retificada: prazo de 15 dias.</p>");
    item["data_disponibilizacao"] = Value::from("2026-12-02");
    item["datadisponibilizacao"] = Value::from("02/12/2026");
    item
}

async fn import(firm_id: i64, items: Vec<Value>) -> laravel::Result<()> {
    let plan = ImportPlan {
        from: date(2026, 11, 26),
        to: date(2026, 12, 2),
        case_from: Some(date(2026, 11, 23)),
    };
    import_for_firm(&FakePublicationSource::new(items), firm_id, &plan).await?;
    Ok(())
}

async fn stored(firm_id: i64) -> laravel::Result<Publication> {
    Ok(Publication::query()
        .filter(Publication::firm_id.eq(firm_id) & Publication::source_id.eq(SOURCE_ID))
        .first()
        .await?
        .expect("stored publication"))
}

async fn reviews(deadline_id: i64) -> laravel::Result<Vec<PublicationReview>> {
    PublicationReview::query()
        .filter(PublicationReview::deadline_id.eq(deadline_id))
        .order_by(PublicationReview::id.asc())
        .get()
        .await
}

async fn pending(deadline_id: i64) -> laravel::Result<PublicationReview> {
    let all = reviews(deadline_id).await?;
    assert_eq!(all.len(), 1, "exactly one review");
    Ok(all.into_iter().next().expect("review"))
}

fn review_path(review: &PublicationReview) -> String {
    format!("/erp/juridico/prazos/revisoes-publicacao/{}", review.id)
}

fn decision_path(review: &PublicationReview) -> String {
    format!("{}/decisao", review_path(review))
}

async fn actions(subject_id: i64) -> laravel::Result<Vec<String>> {
    Ok(ActivityLog::query()
        .filter(ActivityLog::subject_type.eq("deadline") & ActivityLog::subject_id.eq(subject_id))
        .order_by(ActivityLog::id.asc())
        .get()
        .await?
        .into_iter()
        .map(|l| l.action)
        .collect())
}

/// The fatal date the preview endpoint shows for `trigger_date`, as the page does before saving.
async fn previewed_fatal(app: &Application, actor: &User, review: &PublicationReview, trigger: Date) -> String {
    let fatal = RefCell::new(String::new());
    app.get(format!("{}/calculo?trigger_date={trigger}", review_path(review)))
        .acting_as(actor)
        .await
        .assert_ok()
        .assert_json_path_where("calculation.fatal_date", |value: String| {
            *fatal.borrow_mut() = value;
            true
        });
    fatal.into_inner()
}

// --- Flagging at import time -------------------------------------------------------------------------------------

#[laravel::test]
async fn a_cancelled_publication_flags_its_open_deadline_without_touching_it(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let original_hash = w.publication.content_sha256.clone();

    import(w.firm_a.id, vec![cancelled()]).await?;

    let review = pending(w.deadline.id).await?;
    assert_eq!(review.kind, KIND_CANCELLED);
    assert_eq!(review.status, "pending");
    assert_eq!(review.previous_sha256, original_hash);
    assert_eq!(review.current_sha256, stored(w.firm_a.id).await?.content_sha256);
    assert_ne!(review.previous_sha256, review.current_sha256);
    assert_eq!(review.fatal_deadline_before, w.deadline.fatal_deadline);

    let deadline = Deadline::find_or_fail(w.deadline.id).await?;
    assert_eq!(
        deadline.fatal_deadline, w.deadline.fatal_deadline,
        "never changed silently"
    );
    assert!(deadline.cancelled_at.is_none());
    assert!(
        actions(w.deadline.id)
            .await?
            .contains(&"deadline.publication_review_opened".to_string())
    );

    Ok(())
}

#[laravel::test]
async fn changed_content_flags_the_deadline_as_changed(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;

    import(w.firm_a.id, vec![changed()]).await?;

    assert_eq!(pending(w.deadline.id).await?.kind, KIND_CHANGED);

    Ok(())
}

#[laravel::test]
async fn reimporting_while_pending_does_not_duplicate_and_a_cancellation_wins(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let original_hash = w.publication.content_sha256.clone();

    import(w.firm_a.id, vec![changed()]).await?;
    import(w.firm_a.id, vec![changed()]).await?;
    import(w.firm_a.id, vec![cancelled()]).await?;
    import(w.firm_a.id, vec![cancelled()]).await?;

    let review = pending(w.deadline.id).await?;
    assert_eq!(review.kind, KIND_CANCELLED);
    assert_eq!(
        review.previous_sha256, original_hash,
        "keeps the hash the deadline came from"
    );
    assert_eq!(review.current_sha256, stored(w.firm_a.id).await?.content_sha256);

    Ok(())
}

#[laravel::test]
async fn closed_deadlines_are_not_flagged(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let mut deadline = Deadline::find_or_fail(w.deadline.id).await?;
    update!(deadline {
        completed_at: Some(laravel::now().timestamp())
    })
    .await?;

    import(w.firm_a.id, vec![cancelled()]).await?;

    assert!(reviews(w.deadline.id).await?.is_empty());

    Ok(())
}

// --- Decisions (state machine) -----------------------------------------------------------------------------------

#[laravel::test]
async fn keeping_leaves_the_deadline_as_it_was(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    import(w.firm_a.id, vec![changed()]).await?;
    let review = pending(w.deadline.id).await?;

    app.post(decision_path(&review))
        .acting_as(&w.admin_a)
        .form([
            ("decision", "keep"),
            ("reason", "Retificação só corrigiu o nome da parte."),
        ])
        .await
        .assert_redirect();

    let review = PublicationReview::find_or_fail(review.id).await?;
    assert_eq!(review.status, "kept");
    assert_eq!(review.decided_by_id, Some(w.admin_a.id));
    assert!(review.decided_at.is_some());
    let deadline = Deadline::find_or_fail(w.deadline.id).await?;
    assert_eq!(deadline.fatal_deadline, w.deadline.fatal_deadline);
    assert_eq!(deadline.trigger_date, w.deadline.trigger_date);
    assert!(
        actions(w.deadline.id)
            .await?
            .contains(&"deadline.publication_review_kept".to_string())
    );

    Ok(())
}

#[laravel::test]
async fn recalculating_reruns_the_engine_with_the_confirmed_trigger_date(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    import(w.firm_a.id, vec![changed()]).await?;
    let review = pending(w.deadline.id).await?;
    let new_trigger = date(2026, 12, 2);

    let fatal = previewed_fatal(&app, &w.admin_a, &review, new_trigger).await;
    assert_ne!(
        fatal,
        w.deadline.fatal_deadline.to_string(),
        "one more day of availability moves it"
    );

    app.post(decision_path(&review))
        .acting_as(&w.admin_a)
        .form([
            ("decision", "recalculate".to_string()),
            ("trigger_date", new_trigger.to_string()),
            ("confirmed_fatal_deadline", fatal.clone()),
        ])
        .await
        .assert_redirect();

    let deadline = Deadline::find_or_fail(w.deadline.id).await?;
    assert_eq!(deadline.fatal_deadline.to_string(), fatal);
    assert_eq!(deadline.trigger_date, Some(new_trigger));
    assert_eq!(deadline.availability_date, Some(new_trigger));
    assert_eq!(deadline.length, w.deadline.length, "same rule");
    assert_eq!(deadline.unit, w.deadline.unit);
    assert_ne!(deadline.calculation, w.deadline.calculation, "new trail stored");

    let review = PublicationReview::find_or_fail(review.id).await?;
    assert_eq!(review.status, "recalculated");
    assert_eq!(review.trigger_date_after, Some(new_trigger));
    assert_eq!(review.fatal_deadline_after.map(|d| d.to_string()), Some(fatal));
    assert!(
        actions(w.deadline.id)
            .await?
            .contains(&"deadline.publication_review_recalculated".to_string())
    );

    Ok(())
}

#[laravel::test]
async fn a_fatal_date_the_user_did_not_see_is_refused(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    import(w.firm_a.id, vec![changed()]).await?;
    let review = pending(w.deadline.id).await?;

    app.post(decision_path(&review))
        .acting_as(&w.admin_a)
        .form([
            ("decision", "recalculate"),
            ("trigger_date", "2026-12-02"),
            ("confirmed_fatal_deadline", "2027-03-01"),
        ])
        .await
        .assert_invalid(&["trigger_date"]);
    app.post(decision_path(&review))
        .acting_as(&w.admin_a)
        .form([("decision", "recalculate"), ("trigger_date", "2026-12-02")])
        .await
        .assert_invalid(&["trigger_date"]);

    assert_eq!(PublicationReview::find_or_fail(review.id).await?.status, "pending");
    assert_eq!(
        Deadline::find_or_fail(w.deadline.id).await?.fatal_deadline,
        w.deadline.fatal_deadline
    );

    Ok(())
}

#[laravel::test]
async fn cancelling_requires_a_reason_and_closes_the_deadline(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    import(w.firm_a.id, vec![cancelled()]).await?;
    let review = pending(w.deadline.id).await?;

    app.post(decision_path(&review))
        .acting_as(&w.admin_a)
        .form([("decision", "cancel")])
        .await
        .assert_invalid_messages(&[("reason", "Informe o motivo do cancelamento do prazo.")]);

    app.post(decision_path(&review))
        .acting_as(&w.admin_a)
        .form([
            ("decision", "cancel"),
            ("reason", "Publicação cancelada pelo tribunal."),
        ])
        .await
        .assert_redirect();

    let deadline = Deadline::find_or_fail(w.deadline.id).await?;
    assert!(deadline.cancelled_at.is_some());
    assert_eq!(deadline.cancelled_by_id, Some(w.admin_a.id));
    assert_eq!(
        deadline.cancellation_reason.as_deref(),
        Some("Publicação cancelada pelo tribunal.")
    );
    assert!(deadline.completed_at.is_none());
    assert_eq!(PublicationReview::find_or_fail(review.id).await?.status, "cancelled");

    let log = ActivityLog::query()
        .filter(ActivityLog::action.eq("deadline.cancelled") & ActivityLog::subject_id.eq(w.deadline.id))
        .first()
        .await?
        .expect("logged");
    assert!(
        !log.metadata.to_string().contains("tribunal"),
        "free-text reason is not logged"
    );

    // A cancelled deadline is closed: gone from the open list.
    app.get("/erp/juridico/prazos")
        .acting_as(&w.admin_a)
        .await
        .assert_inertia()
        .has_count("deadlines", 0)
        .has_count("publication_reviews", 0);

    // ...and closed to the #29 workflow: it can't be started, filed or completed any more.
    app.post(format!("/erp/juridico/prazos/{}/inicio", w.deadline.id))
        .acting_as(&w.admin_a)
        .await
        .assert_invalid_messages(&[("workflow", "Este prazo foi cancelado e não admite mais andamento.")]);
    app.get(format!("/erp/juridico/prazos/{}", w.deadline.id))
        .acting_as(&w.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .satisfies::<Option<String>>("deadline.cancelled_on", |on| on.is_some())
        .equals("abilities.assign", false)
        .equals("abilities.start", false)
        .equals("abilities.file", false)
        .equals("abilities.check", false);
    let deadline = Deadline::find_or_fail(w.deadline.id).await?;
    assert!(
        deadline
            .clone()
            .mark_completed(&w.admin_a)
            .await?
            .completed_at
            .is_none()
    );

    Ok(())
}

#[laravel::test]
async fn a_decided_review_cannot_be_decided_again(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    import(w.firm_a.id, vec![cancelled()]).await?;
    let review = pending(w.deadline.id).await?;

    app.post(decision_path(&review))
        .acting_as(&w.admin_a)
        .form([("decision", "keep")])
        .await
        .assert_redirect();
    app.post(decision_path(&review))
        .acting_as(&w.admin_a)
        .form([("decision", "cancel"), ("reason", "Mudei de ideia.")])
        .await
        .assert_invalid_messages(&[("decision", "Esta revisão já foi decidida.")]);

    assert_eq!(PublicationReview::find_or_fail(review.id).await?.status, "kept");
    assert!(Deadline::find_or_fail(w.deadline.id).await?.cancelled_at.is_none());

    // A later change opens a fresh review: the decided one stays as history.
    import(w.firm_a.id, vec![original()]).await?;
    let all = reviews(w.deadline.id).await?;
    assert_eq!(all.len(), 2);
    assert_eq!(all[1].status, "pending");

    Ok(())
}

#[laravel::test]
async fn a_deadline_closed_meanwhile_can_only_be_kept(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    import(w.firm_a.id, vec![cancelled()]).await?;
    let review = pending(w.deadline.id).await?;
    let mut deadline = Deadline::find_or_fail(w.deadline.id).await?;
    update!(deadline {
        completed_at: Some(laravel::now().timestamp())
    })
    .await?;

    app.post(decision_path(&review))
        .acting_as(&w.admin_a)
        .form([("decision", "cancel"), ("reason", "Cancelada.")])
        .await
        .assert_invalid(&["decision"]);
    app.post(decision_path(&review))
        .acting_as(&w.admin_a)
        .form([("decision", "keep")])
        .await
        .assert_redirect();

    assert_eq!(PublicationReview::find_or_fail(review.id).await?.status, "kept");

    Ok(())
}

#[laravel::test]
async fn a_publication_decision_supersedes_a_pending_calendar_review(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    import(w.firm_a.id, vec![cancelled()]).await?;
    let review = pending(w.deadline.id).await?;
    let calendar_review = create!(DeadlineReview {
        firm_id: w.firm_a.id,
        deadline_id: w.deadline.id,
        status: "pending".to_string(),
        previous_fatal_deadline: w.deadline.fatal_deadline,
        proposed_fatal_deadline: w.deadline.fatal_deadline,
        previous_soft_deadline: w.deadline.soft_deadline,
        proposed_soft_deadline: w.deadline.soft_deadline,
        reason: "Calendário forense".to_string(),
        proposed_calculation: serde_json::json!({}),
    })
    .await?;

    app.post(decision_path(&review))
        .acting_as(&w.admin_a)
        .form([("decision", "cancel"), ("reason", "Publicação cancelada.")])
        .await
        .assert_redirect();

    assert_eq!(
        DeadlineReview::find_or_fail(calendar_review.id).await?.status,
        "superseded"
    );

    Ok(())
}

// --- Where it shows ----------------------------------------------------------------------------------------------

#[laravel::test]
async fn pending_reviews_show_on_prazos_the_case_page_and_the_agenda(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    import(w.firm_a.id, vec![cancelled()]).await?;
    let review = pending(w.deadline.id).await?;

    app.get("/erp/juridico/prazos")
        .acting_as(&w.admin_a)
        .await
        .assert_inertia()
        .component("Erp/Law/Deadlines/Index")
        .has_count("publication_reviews", 1)
        .equals("publication_reviews.0.id", review.id)
        .equals("publication_reviews.0.deadline_id", w.deadline.id)
        .equals("publication_reviews.0.kind", "cancelled")
        .equals("publication_reviews.0.case_label", CASE_NUMBER);

    app.get(format!("/erp/juridico/cases/{}", w.case_a.id))
        .acting_as(&w.admin_a)
        .await
        .assert_inertia()
        .equals("deadlines.0.publication_review_id", review.id);

    let fatal = w.deadline.fatal_deadline;
    app.get(format!("/erp/juridico/agenda?view=list&from={fatal}&to={fatal}"))
        .acting_as(&w.admin_a)
        .await
        .assert_inertia()
        .satisfies("items", |items: Vec<Value>| {
            items
                .iter()
                .any(|i| i["kind"] == "deadline" && i["publication_review_id"] == review.id)
        });

    app.get(review_path(&review))
        .acting_as(&w.admin_a)
        .await
        .assert_inertia()
        .component("Erp/Law/PublicationReviews/Show")
        .equals("review.status", "pending")
        .equals("deadline.id", w.deadline.id)
        .equals("legal_case.case_number", CASE_NUMBER)
        .equals("can_decide", true);

    Ok(())
}

// --- Permissions, tenants, sealed cases --------------------------------------------------------------------------

#[laravel::test]
async fn viewers_see_reviews_but_only_case_managers_decide(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    import(w.firm_a.id, vec![cancelled()]).await?;
    let review = pending(w.deadline.id).await?;
    let collaborator = user("colaborador@gammarogoncalves.com.br").await?;

    app.get(review_path(&review))
        .acting_as(&collaborator)
        .await
        .assert_inertia()
        .equals("can_decide", false);
    app.post(decision_path(&review))
        .acting_as(&collaborator)
        .form([("decision", "keep")])
        .await
        .assert_forbidden();
    app.get(format!("{}/calculo?trigger_date=2026-12-02", review_path(&review)))
        .acting_as(&collaborator)
        .await
        .assert_forbidden();

    assert_eq!(PublicationReview::find_or_fail(review.id).await?.status, "pending");

    Ok(())
}

#[laravel::test]
async fn other_firms_never_see_or_decide_a_review(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    import(w.firm_a.id, vec![cancelled()]).await?;
    let review = pending(w.deadline.id).await?;

    app.get(review_path(&review))
        .acting_as(&w.admin_b)
        .await
        .assert_not_found();
    app.get(format!("{}/calculo?trigger_date=2026-12-02", review_path(&review)))
        .acting_as(&w.admin_b)
        .await
        .assert_not_found();
    app.post(decision_path(&review))
        .acting_as(&w.admin_b)
        .form([("decision", "cancel"), ("reason", "x")])
        .await
        .assert_not_found();
    app.get("/erp/juridico/prazos")
        .acting_as(&w.admin_b)
        .await
        .assert_inertia()
        .has_count("publication_reviews", 0);

    assert_eq!(PublicationReview::find_or_fail(review.id).await?.status, "pending");
    assert!(Deadline::find_or_fail(w.deadline.id).await?.cancelled_at.is_none());

    Ok(())
}

#[laravel::test]
async fn a_sealed_case_review_is_flagged_but_hidden_from_non_members(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let mut case = LegalCase::find_or_fail(w.case_a.id).await?;
    case.seal(w.admin_a.id).await?;
    import(w.firm_a.id, vec![cancelled()]).await?;
    let review = pending(w.deadline.id).await?;
    let outsider = user("autonomo@gammarogoncalves.com.br").await?;

    app.get(review_path(&review))
        .acting_as(&outsider)
        .await
        .assert_not_found();
    app.post(decision_path(&review))
        .acting_as(&outsider)
        .form([("decision", "keep")])
        .await
        .assert_not_found();
    app.get("/erp/juridico/prazos")
        .acting_as(&outsider)
        .await
        .assert_inertia()
        .has_count("publication_reviews", 0);

    // Members see the real CNJ number (decrypted through `LegalCase::text`).
    app.get("/erp/juridico/prazos")
        .acting_as(&w.admin_a)
        .await
        .assert_inertia()
        .equals("publication_reviews.0.case_label", CASE_NUMBER);

    let logs = ActivityLog::query()
        .filter(ActivityLog::subject_type.eq("deadline") & ActivityLog::subject_id.eq(w.deadline.id))
        .get()
        .await?;
    assert!(logs.iter().all(|l| !l.metadata.to_string().contains("1000123")));

    Ok(())
}

#[laravel::test]
async fn the_dashboard_counts_the_assignees_pending_reviews(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    import(w.firm_a.id, vec![cancelled()]).await?;
    let review = pending(w.deadline.id).await?;
    let collaborator = user("colaborador@gammarogoncalves.com.br").await?;

    app.get("/erp")
        .acting_as(&w.admin_a)
        .await
        .assert_inertia()
        .component("Erp/Dashboard")
        .equals("publication_ops.my_pending_reviews", 1)
        .equals("publication_ops.my_reviews.0.id", review.id);
    app.get("/erp")
        .acting_as(&collaborator)
        .await
        .assert_inertia()
        .equals("publication_ops.my_pending_reviews", 0);
    app.get("/erp")
        .acting_as(&w.admin_b)
        .await
        .assert_inertia()
        .equals("publication_ops.my_pending_reviews", 0);

    Ok(())
}

// --- #107, #81 round 2 G4/G5 --------------------------------------------------------------------------------------

#[laravel::test]
async fn a_corrected_communication_keeps_the_original_date_and_offers_the_corrected_one(
    app: Application,
) -> laravel::Result<()> {
    let w = world(&app).await?;
    let original_fatal = w.deadline.fatal_deadline;

    import(w.firm_a.id, vec![changed()]).await?;
    let review = pending(w.deadline.id).await?;
    let offered = previewed_fatal(&app, &w.admin_a, &review, date(2026, 12, 2)).await;

    app.get(review_path(&review))
        .acting_as(&w.admin_a)
        .await
        .assert_inertia()
        .equals("deadline.fatal_deadline", original_fatal.to_string())
        .equals("correction.trigger_date", "2026-12-02")
        .equals("correction.from_new_availability", true)
        .equals("correction.fatal_deadline", offered.clone())
        .equals("suggested_trigger_date", "2026-12-02");

    // The original (earlier) date stays active until the lawyer decides.
    assert_eq!(
        Deadline::find_or_fail(w.deadline.id).await?.fatal_deadline,
        original_fatal
    );
    assert!(offered > original_fatal.to_string());
    Ok(())
}

#[laravel::test]
async fn a_cancelled_communication_offers_no_corrected_date_and_changes_nothing(
    app: Application,
) -> laravel::Result<()> {
    let w = world(&app).await?;

    import(w.firm_a.id, vec![cancelled()]).await?;
    let review = pending(w.deadline.id).await?;

    app.get(review_path(&review))
        .acting_as(&w.admin_a)
        .await
        .assert_inertia()
        .equals("review.kind", KIND_CANCELLED)
        .equals("correction", Value::Null);
    assert_eq!(
        Deadline::find_or_fail(w.deadline.id).await?.fatal_deadline,
        w.deadline.fatal_deadline
    );
    Ok(())
}

#[laravel::test]
async fn only_availability_triggered_deadlines_get_a_corrected_date(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let mut deadline = w.deadline.clone();
    update!(deadline {
        trigger_kind: Some(app::support::deadlines::TriggerKind::Manual),
    })
    .await?;

    import(w.firm_a.id, vec![changed()]).await?;
    let review = pending(w.deadline.id).await?;

    app.get(review_path(&review))
        .acting_as(&w.admin_a)
        .await
        .assert_inertia()
        .equals("review.kind", KIND_CHANGED)
        .equals("correction", Value::Null);
    Ok(())
}
