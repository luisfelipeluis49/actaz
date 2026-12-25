//! Criminal deadlines through the pages (#519): the form, the correction, the publication and the list of civil counts to
//! review. The count itself, date by date: `tests/deadline_engine/criminal.rs`.

mod acts;
mod childhood;
mod courts;
mod examples;
mod meanwhile;
mod on_appeal;
mod without_area;

use app::models::{CourtUnit, Deadline, DeadlineChange, Firm, LegalCase, Publication, User};
use app::support::deadlines::RecessRule;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, civil::date};
use serde_json::Value;

use crate::common::members::{ADMIN_EMAIL, member_with_permissions, seeded_firm, seeded_user};

const NUMBER: &str = "0001234-03.2026.8.26.0100";
type Form = Vec<(&'static str, String)>;

struct World {
    firm: Firm,
    admin: User,
    criminal: LegalCase,
}

async fn world(app: &Application) -> laravel::Result<World> {
    app.travel_to("2026-12-01T15:00:00Z".parse::<Timestamp>()?);
    let firm = seeded_firm().await?;
    let criminal = case_of(&firm, "direito-penal").await?;
    Ok(World {
        admin: seeded_user(ADMIN_EMAIL).await?,
        firm,
        criminal,
    })
}

async fn case_of(firm: &Firm, area: &str) -> laravel::Result<LegalCase> {
    create!(LegalCase::factory() {
        firm_id: firm.id,
        title: format!("Processo de {area}"),
        case_number: Some(NUMBER.to_string()),
        practice_area: Some(area.to_string()),
    })
    .await
}

async fn unit_code(external_code: &str) -> laravel::Result<String> {
    let unit = CourtUnit::query()
        .filter(CourtUnit::external_code.eq(external_code))
        .first()
        .await?
        .expect("seeded unit");
    Ok(format!("8.26/{}", unit.id))
}

/// Published on a Monday, 14/12/2026 or 01/02/2027.
fn facts(case: &LegalCase, published: &str, count: (&str, &str)) -> Form {
    [
        ("title", "Resposta à acusação"),
        ("kind", count.0),
        ("trigger_kind", "publication"),
        ("trigger_date", published),
        ("length", "10"),
        ("unit", count.1),
        ("soft_offset_days", "2"),
    ]
    .into_iter()
    .map(|(name, value)| (name, value.to_string()))
    .chain([("legal_case_id", case.id.to_string())])
    .collect()
}

const CRIMINAL: (&str, &str) = ("criminal", "days");
const CIVIL: (&str, &str) = ("procedural", "business_days");

fn and(mut form: Form, name: &'static str, value: &str) -> Form {
    form.retain(|(field, _)| *field != name);
    form.push((name, value.to_string()));
    form
}

async fn preview(app: &Application, user: &User, form: &Form) -> Value {
    let query: Vec<String> = form
        .iter()
        .filter(|(name, _)| *name != "title")
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    let response = app
        .get(format!("/erp/juridico/prazos/calculo?{}", query.join("&")))
        .acting_as(user)
        .await;
    response.assert_ok();
    response.json()["calculation"].clone()
}

fn warns(calculation: &Value, code: &str) -> bool {
    calculation["warnings"]
        .as_array()
        .is_some_and(|all| all.iter().any(|warning| warning["code"] == code))
}

async fn save(app: &Application, user: &User, form: Form) -> laravel::Result<Deadline> {
    app.post("/erp/juridico/prazos")
        .acting_as(user)
        .form(form)
        .await
        .assert_redirect_to("/erp/juridico/prazos");
    Ok(Deadline::query()
        .order_by(Deadline::id.desc())
        .first()
        .await?
        .expect("stored deadline"))
}

/// The two counts of the walkthrough: days 02 to 11/02 (CPP art. 798) against ten business days around Carnival, 02 to
/// 05, 10 to 12 and 15 to 17/02 (CPC art. 219).
#[laravel::test]
async fn ten_days_end_earlier_than_ten_business_days(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let criminal = preview(&app, &w.admin, &facts(&w.criminal, "2027-02-01", CRIMINAL)).await;
    assert_eq!(criminal["fatal_date"], "2027-02-11");
    assert!(!warns(&criminal, "kind_against_area"));

    let civil = preview(&app, &w.admin, &facts(&w.criminal, "2027-02-01", CIVIL)).await;
    assert_eq!(civil["fatal_date"], "2027-02-17");
    assert!(warns(&civil, "kind_against_area"));

    let other = case_of(&w.firm, "direito-civil").await?;
    let reverse = preview(&app, &w.admin, &facts(&other, "2027-02-01", CRIMINAL)).await;
    assert!(warns(&reverse, "kind_against_area"));

    let stored = save(&app, &w.admin, facts(&w.criminal, "2027-02-01", CRIMINAL)).await?;
    assert_eq!(
        (stored.kind.as_str(), stored.fatal_deadline),
        ("criminal", date(2027, 2, 11))
    );
    assert_eq!(
        stored.recess_rule, None,
        "nobody was asked: the days do not meet 20/12 to 20/01"
    );
    Ok(())
}

/// Published Mon 14/12/2026. With an accused in custody the days run on, 15 to 24/12. Without an exception they are 15
/// to 19/12 (5) and 21 to 25/01 (10), a Monday.
#[laravel::test]
async fn the_year_end_question_is_answered_before_saving(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let form = facts(&w.criminal, "2026-12-14", CRIMINAL);
    let unanswered = preview(&app, &w.admin, &form).await;
    assert_eq!(unanswered["fatal_date"], "2026-12-24", "the earlier date");
    assert!(warns(&unanswered, "criminal_recess_unanswered"));
    app.post("/erp/juridico/prazos")
        .acting_as(&w.admin)
        .form(form.clone())
        .await
        .assert_invalid_messages(&[("recess_rule", "Art. 798-A do CPP")]);
    assert_eq!(Deadline::query().count().await?, 0);

    let custody = save(&app, &w.admin, and(form.clone(), "recess_rule", "custody")).await?;
    assert_eq!(custody.fatal_deadline, date(2026, 12, 24));
    assert_eq!(custody.recess_rule, Some(RecessRule::Custody));
    let suspended = save(&app, &w.admin, and(form, "recess_rule", "suspended")).await?;
    assert_eq!(suspended.fatal_deadline, date(2027, 1, 25));
    Ok(())
}

#[laravel::test]
async fn the_rules_of_the_cpc_are_refused(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let form = facts(&w.criminal, "2027-02-01", CRIMINAL);
    for (name, value, field) in [
        ("unit", "business_days", "unit"),
        ("doubled_reason", "public_treasury", "doubled_reason"),
        ("trigger_kind", "electronic_citation_confirmed", "trigger_kind"),
    ] {
        app.post("/erp/juridico/prazos")
            .acting_as(&w.admin)
            .form(and(form.clone(), name, value))
            .await
            .assert_invalid(&[field]);
    }
    let doubled = and(form, "doubled_reason", "public_defender");
    // Twenty days, 02 to 21/02, a Sunday: Monday 22/02 (CPP art. 798 §3º).
    assert_eq!(preview(&app, &w.admin, &doubled).await["fatal_date"], "2027-02-22");
    Ok(())
}

/// A deadline that was counted as civil stays as it is until a person corrects it from the list.
#[laravel::test]
async fn civil_counts_in_criminal_cases_wait_for_a_person(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let civil = save(&app, &w.admin, facts(&w.criminal, "2027-02-01", CIVIL)).await?;
    let other = case_of(&w.firm, "direito-civil").await?;
    save(&app, &w.admin, facts(&other, "2027-02-01", CIVIL)).await?;
    let list = app.get("/erp/juridico/prazos").acting_as(&w.admin).await;
    list.assert_inertia()
        .has_count("civil_in_criminal", 1)
        .equals("civil_in_criminal.0.id", civil.id)
        .equals("civil_in_criminal.0.fatal_deadline", "2027-02-17")
        .equals("civil_in_criminal.0.criminal_fatal_date", "2027-02-11");
    assert_eq!(
        Deadline::find_or_fail(civil.id).await?.fatal_deadline,
        date(2027, 2, 17)
    );

    let edit = format!("/erp/juridico/prazos/{}/correcao", civil.id);
    app.get(format!("{edit}?contagem=penal"))
        .acting_as(&w.admin)
        .await
        .assert_inertia()
        .equals("criminal_count", true)
        .equals("facts.kind", "procedural");
    let mut form = facts(&w.criminal, "2027-02-01", CRIMINAL);
    form.push(("seen_revision", civil.revision()));
    form.push(("confirmed_fatal_deadline", "2027-02-11".to_string()));
    form.push(("reason", "O processo é penal.".to_string()));
    app.put(edit).acting_as(&w.admin).form(form).await.assert_redirect();
    assert_corrected(&app, &w, civil.id).await
}

async fn assert_corrected(app: &Application, w: &World, id: i64) -> laravel::Result<()> {
    let now = Deadline::find_or_fail(id).await?;
    assert_eq!((now.kind.as_str(), now.fatal_deadline), ("criminal", date(2027, 2, 11)));
    let change = DeadlineChange::query().first().await?.expect("history");
    assert_eq!(change.previous_fatal_deadline, date(2027, 2, 17));
    app.get("/erp/juridico/prazos")
        .acting_as(&w.admin)
        .await
        .assert_inertia()
        .has_count("civil_in_criminal", 0);
    Ok(())
}

#[laravel::test]
async fn the_list_never_names_a_case_the_person_cannot_see(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    save(&app, &w.admin, facts(&w.criminal, "2027-02-01", CIVIL)).await?;
    let reader = member_with_permissions(&w.firm, &["law.cases.view"]).await?;
    let rows = async |expected: usize| {
        app.get("/erp/juridico/prazos")
            .acting_as(&reader)
            .await
            .assert_inertia()
            .has_count("civil_in_criminal", expected);
    };
    rows(1).await;
    w.criminal.clone().seal(w.admin.id).await?;
    rows(0).await;
    Ok(())
}

/// Available Thu 10/12/2026, published Fri 11/12: days 14 to 18/12, before the suspension.
#[laravel::test]
async fn a_publication_of_a_criminal_case_makes_a_criminal_deadline(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let publication = create!(Publication::factory() {
        firm_id: w.firm.id,
        case_number: Some(NUMBER.to_string()),
        availability_date: date(2026, 12, 10),
        legal_case_id: Some(w.criminal.id),
        status: "matched",
    })
    .await?;
    let page = format!("/erp/juridico/publicacoes/{}", publication.id);
    app.get(&page)
        .acting_as(&w.admin)
        .await
        .assert_inertia()
        .equals("linked_case.criminal", true);
    let form = [
        ("title", "Apelação"),
        ("kind", "criminal"),
        ("length", "5"),
        ("unit", "days"),
        ("soft_offset_days", "1"),
    ];
    app.post(format!("{page}/prazos"))
        .acting_as(&w.admin)
        .form(form)
        .await
        .assert_redirect_to(&page);
    let deadline = Deadline::query().first().await?.expect("deadline");
    assert_eq!(
        (deadline.kind.as_str(), deadline.fatal_deadline),
        ("criminal", date(2026, 12, 18))
    );
    Ok(())
}
