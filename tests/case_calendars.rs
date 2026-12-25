//! The court calendar a case uses (#519): the comarca written on it, or the answer given once. Every date starts from a
//! publication on Fri 22/01/2027 and counts five business days (Art. 219 CPC): 25 to 29/01, or, in São Paulo, whose
//! anniversary is 25/01 (Lei Municipal 14.485/2007), 26 to 29/01 and Mon 01/02.

use app::models::{ActivityLog, CourtUnit, Deadline, Firm, LegalCase, User};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, civil::date};
use serde_json::Value;

use crate::common::members::{ADMIN_EMAIL, seeded_firm, seeded_user};

const NUMBER: &str = "0001234-03.2026.8.26.0100";
const IN_SAO_PAULO: &str = "2027-02-01";
const NOWHERE: &str = "2027-01-29";

struct World {
    firm: Firm,
    admin: User,
}

async fn world(app: &Application) -> laravel::Result<World> {
    app.travel_to("2027-01-22T15:00:00Z".parse::<Timestamp>()?);
    Ok(World {
        firm: seeded_firm().await?,
        admin: seeded_user(ADMIN_EMAIL).await?,
    })
}

async fn case_in(w: &World, district: Option<&str>) -> laravel::Result<LegalCase> {
    create!(LegalCase::factory() {
        firm_id: w.firm.id,
        title: "Ação de Cobrança A",
        case_number: Some(NUMBER.to_string()),
        district: district.map(ToString::to_string),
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

async fn preview(app: &Application, w: &World, case: &LegalCase, more: &str) -> Value {
    let url = format!(
        "/erp/juridico/prazos/calculo?legal_case_id={}&kind=procedural&trigger_kind=publication&trigger_date=2027-01-22&length=5&unit=business_days{more}",
        case.id
    );
    let response = app.get(url).acting_as(&w.admin).await;
    response.assert_ok();
    response.json()
}

async fn assert_counts(app: &Application, w: &World, case: &LegalCase, fatal: &str, why: &str) {
    let shown = preview(app, w, case, "").await;
    assert_eq!(shown["calculation"]["fatal_date"], fatal, "{why}");
}

async fn assert_asked(app: &Application, w: &World, case: &LegalCase, asked: bool) {
    app.get(format!("/erp/juridico/prazos/novo?processo={}", case.id))
        .acting_as(&w.admin)
        .await
        .assert_inertia()
        .first("cases", |row| {
            row.equals("id", case.id).equals("asks_place", asked).etc()
        });
}

fn form(case: &LegalCase, place: &str) -> Vec<(&'static str, String)> {
    [
        ("title", "Manifestação"),
        ("kind", "procedural"),
        ("trigger_kind", "publication"),
        ("trigger_date", "2027-01-22"),
        ("length", "5"),
        ("unit", "business_days"),
        ("soft_offset_days", "1"),
        ("case_place", place),
    ]
    .into_iter()
    .map(|(name, value)| (name, value.to_string()))
    .chain([("legal_case_id", case.id.to_string())])
    .collect()
}

#[laravel::test]
async fn the_comarca_written_on_the_case_chooses_the_calendar(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let written = [
        "São Paulo",
        "sao  paulo",
        "Comarca de São Paulo",
        "São Paulo/SP",
        "São Paulo - SP",
    ];
    for district in written {
        let case = case_in(&w, Some(district)).await?;
        assert_counts(&app, &w, &case, IN_SAO_PAULO, district).await;
        case.delete().await?;
    }
    let case = case_in(&w, Some("São Paulo")).await?;
    assert_eq!(
        preview(&app, &w, &case, "").await["court_ref"],
        unit_code("7066").await?.as_str()
    );
    assert_asked(&app, &w, &case, false).await;
    // The court chosen for this one deadline wins.
    let bare = preview(&app, &w, &case, "&court_ref=8.26").await;
    assert_eq!(bare["calculation"]["fatal_date"], NOWHERE);
    Ok(())
}

/// A holiday of the wrong place would make the date late, so a name that is not exactly one place counts for nothing.
#[laravel::test]
async fn a_name_that_is_not_one_known_place_only_asks(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    for district in [
        "Foro Central",
        "São Paulo do Potengi",
        "São Paulo/RJ",
        "Santo Amaro, São Paulo",
    ] {
        let case = case_in(&w, Some(district)).await?;
        assert_counts(&app, &w, &case, NOWHERE, district).await;
        assert_asked(&app, &w, &case, true).await;
        case.delete().await?;
    }
    // On appeal the deadline runs at the seat of the tribunal, not in the comarca the case came from, so nobody
    // is asked for one.
    let mut appeal = case_in(&w, Some("São Paulo")).await?;
    update!(appeal {
        instance: Some("second".to_string())
    })
    .await?;
    assert_counts(&app, &w, &appeal, NOWHERE, "second instance").await;
    assert_asked(&app, &w, &appeal, false).await;
    Ok(())
}

#[laravel::test]
async fn a_case_without_a_number_uses_the_court_written_on_it(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let mut case = case_in(&w, Some("São Paulo")).await?;
    update!(case {
        case_number: None,
        court: Some("TJSP".to_string())
    })
    .await?;
    assert_counts(&app, &w, &case, IN_SAO_PAULO, "TJSP").await;
    update!(case {
        court: Some("Tribunal".to_string())
    })
    .await?;
    assert!(preview(&app, &w, &case, "").await["court_ref"].is_null());
    assert_asked(&app, &w, &case, false).await;
    Ok(())
}

#[laravel::test]
async fn the_place_is_asked_once_and_stays_on_the_case(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let case = case_in(&w, None).await?;
    let sao_paulo = unit_code("7066").await?;
    assert_asked(&app, &w, &case, true).await;
    let shown = preview(&app, &w, &case, &format!("&case_place={sao_paulo}")).await;
    assert_eq!(shown["calculation"]["fatal_date"], IN_SAO_PAULO);
    assert_eq!(
        LegalCase::find_or_fail(case.id).await?.calendar_ref,
        None,
        "a preview keeps nothing"
    );

    app.post("/erp/juridico/prazos")
        .acting_as(&w.admin)
        .form(form(&case, &sao_paulo))
        .await
        .assert_redirect_to("/erp/juridico/prazos");
    let deadline = Deadline::query().first().await?.expect("deadline");
    assert_eq!(deadline.fatal_deadline, date(2027, 2, 1));
    assert_eq!(deadline.court_ref.as_deref(), Some(sao_paulo.as_str()));
    assert_asked(&app, &w, &case, false).await;
    assert_counts(&app, &w, &case, IN_SAO_PAULO, "the answer").await;
    let logged = ActivityLog::query().filter(ActivityLog::action.eq("legal_case.calendar_chosen"));
    assert_eq!(logged.count().await?, 1);
    Ok(())
}

#[laravel::test]
async fn an_unlisted_place_is_an_answer_and_another_court_is_not(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let case = case_in(&w, None).await?;
    for wrong in ["8.26/999999", "5.02", "comarca"] {
        app.post("/erp/juridico/prazos")
            .acting_as(&w.admin)
            .form(form(&case, wrong))
            .await
            .assert_invalid(&["case_place"]);
    }
    assert_eq!(Deadline::query().count().await?, 0);
    app.post("/erp/juridico/prazos")
        .acting_as(&w.admin)
        .form(form(&case, "8.26"))
        .await
        .assert_redirect_to("/erp/juridico/prazos");
    assert_asked(&app, &w, &case, false).await;
    assert_counts(&app, &w, &case, NOWHERE, "no city holiday is known").await;
    Ok(())
}

#[laravel::test]
async fn a_case_that_moves_forgets_the_answer(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let mut case = case_in(&w, Some("Foro Central")).await?;
    update!(case {
        calendar_ref: Some("8.26".to_string())
    })
    .await?;
    let save = async |district: &str| {
        let fields = [
            ("title", "Ação de Cobrança A"),
            ("case_type", "judicial"),
            ("status", "active"),
            ("case_number", NUMBER),
            ("district", district),
        ];
        let page = format!("/erp/juridico/cases/{}", case.id);
        app.put(&page)
            .acting_as(&w.admin)
            .form(fields)
            .await
            .assert_redirect_to(&page);
    };
    save("Foro Central").await;
    assert_counts(&app, &w, &case, NOWHERE, "nothing moved").await;
    assert_asked(&app, &w, &case, false).await;
    save("São Paulo").await;
    assert_counts(&app, &w, &case, IN_SAO_PAULO, "the new comarca").await;
    Ok(())
}
