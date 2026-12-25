//! Cancelled or changed publications and their derived deadlines (#91): the import flags open deadlines, and a
//! lawyer keeps, recalculates or cancels each one. State machine, idempotency, permissions, sealed cases and tenant
//! isolation. Uses the fake source with the synthetic fixtures in `tests/fixtures/djen`; no HTTP to DJEN.

use std::cell::RefCell;

use app::models::publication_review::{KIND_CANCELLED, KIND_CHANGED};
use app::models::{
    ActivityLog, Deadline, DeadlineReview, Firm, FirmUser, LegalCase, MemberOabRegistration, Profile, Publication,
    PublicationDeadline, PublicationReview, User,
};
use app::services::publications::FakePublicationSource;
use app::services::publications::import::{ImportPlan, import_for_firm};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::civil::{Date, date};
use serde_json::Value;

const PAGE: &str = include_str!("../fixtures/djen/comunicacao.json");
const CANCELLED: &str = include_str!("../fixtures/djen/cancelled_item.json");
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
    let firm_a = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm");
    let admin_a = user("admin@gammarogoncalves.com.br").await?;
    let case_a = seed_case_and_oab(&firm_a, &admin_a).await?;

    let deadline = create_deadline_from_publication(app, &firm_a, admin_a.clone()).await?;

    let admin_b = seed_other_firm_with_admin().await?;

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

/// The revision of the deadline that the page of its review sends back.
async fn shown_revision(review: &PublicationReview) -> laravel::Result<String> {
    Ok(Deadline::find_or_fail(review.deadline_id).await?.revision())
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

mod court_unit;
mod filed_and_by_hand;
mod flagging_and_decisions;
mod views_and_corrections;

async fn seed_case_and_oab(firm_a: &Firm, admin_a: &User) -> laravel::Result<LegalCase> {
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
    Ok(case_a)
}

async fn create_deadline_from_publication(
    app: &Application,
    firm_a: &Firm,
    admin_a: User,
) -> laravel::Result<Deadline> {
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
    Ok(deadline)
}

async fn seed_other_firm_with_admin() -> laravel::Result<User> {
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
    Ok(admin_b)
}
