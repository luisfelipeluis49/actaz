//! The closing date starts the 5 years of retention, so a case that ends always has one (#519).

use laravel::time::civil::{Date, date};

use super::*;

const LIST: &str = "/erp/juridico/processos/sem-encerramento";

async fn save(app: &Application, f: &Fixture, id: i64, status: &str, closed_on: &str) -> laravel::Result<Option<Date>> {
    let form = with(judicial_form("Caso"), "status", status);
    app.put(format!("/erp/juridico/cases/{id}"))
        .acting_as(&f.admin_a)
        .form(with(form, "closed_on", closed_on))
        .await
        .assert_redirect();
    Ok(LegalCase::find_or_fail(id).await?.closed_on)
}

async fn undated_case(firm_id: i64, title: &str, status: &str) -> laravel::Result<LegalCase> {
    create!(LegalCase::factory() {
        firm_id: firm_id,
        title: title,
        status: status,
        opened_on: date(2020, 5, 4),
    })
    .await
}

#[laravel::test]
async fn closing_fills_in_today_and_reopening_takes_it_away(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let id = create!(LegalCase::factory() { firm_id: f.firm_a.id }).await?.id;

    assert_eq!(save(&app, &f, id, "closed", "").await?, Some(today()?));
    assert_eq!(
        save(&app, &f, id, "closed", "2025-02-03").await?,
        Some(date(2025, 2, 3))
    );
    assert_eq!(save(&app, &f, id, "active", "2025-02-03").await?, None);
    assert_eq!(
        save(&app, &f, id, "archived", "2025-02-04").await?,
        Some(date(2025, 2, 4))
    );
    Ok(())
}

/// The form of the case has the same rule as the list, and asks only about a new date.
#[laravel::test]
async fn the_form_refuses_a_date_in_the_future(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let tomorrow = today()?.tomorrow()?;
    let closed = |title| {
        with(
            with(judicial_form(title), "status", "closed"),
            "closed_on",
            &tomorrow.to_string(),
        )
    };
    app.post("/erp/juridico/processos")
        .acting_as(&f.admin_a)
        .form(closed("Novo"))
        .await
        .assert_invalid(&["closed_on"]);
    let mut case = create!(LegalCase::factory() { firm_id: f.firm_a.id, status: "closed" }).await?;
    let path = format!("/erp/juridico/cases/{}", case.id);
    app.put(&path)
        .acting_as(&f.admin_a)
        .form(closed("Encerrado"))
        .await
        .assert_invalid(&["closed_on"]);

    // A date stored before this rule does not block other changes.
    update!(case { closed_on: tomorrow }).await?;
    app.put(&path)
        .acting_as(&f.admin_a)
        .form(closed("Outro título"))
        .await
        .assert_redirect();
    assert_eq!(LegalCase::find_or_fail(case.id).await?.title, "Outro título");
    Ok(())
}

#[laravel::test]
async fn the_list_hides_sealed_cases_and_keeps_its_page(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let lawyer = lawyer(&f.firm_a).await?;
    let mut sealed = undated_case(f.firm_a.id, "Em segredo", "closed").await?;
    sealed.seal(f.admin_a.id).await?;
    let open = undated_case(f.firm_a.id, "Encerrado sem data", "closed").await?;
    app.get(LIST)
        .acting_as(&lawyer)
        .await
        .assert_ok()
        .assert_dont_see("Em segredo")
        .assert_inertia()
        .has_count("cases.data", 1);
    app.put(format!("/erp/juridico/cases/{}/encerramento", sealed.id))
        .acting_as(&lawyer)
        .form([("closed_on", "2022-08-09")])
        .await
        .assert_not_found();

    let second_page = format!("{LIST}?page=2");
    app.put(format!("/erp/juridico/cases/{}/encerramento", open.id))
        .acting_as(&lawyer)
        .from(&second_page)
        .form([("closed_on", "2022-08-09")])
        // The page is empty now, so the last one that exists opens, with the message.
        .follow_redirects()
        .await
        .assert_inertia()
        .equals("cases.current_page", 1)
        .equals("status", "Data de encerramento salva.");
    Ok(())
}

#[laravel::test]
async fn closed_cases_without_a_date_are_listed_until_somebody_gives_it(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let undated = undated_case(f.firm_a.id, "Encerrado sem data", "closed").await?;
    undated_case(f.firm_a.id, "Ainda aberto", "active").await?;
    undated_case(f.firm_b.id, "De outro escritório", "closed").await?;

    app.get("/erp/juridico/processos")
        .acting_as(&f.admin_a)
        .await
        .assert_inertia()
        .equals("missing_closing_dates", 1);
    app.get(LIST)
        .acting_as(&f.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Law/Cases/MissingClosingDates")
        .has_count("cases.data", 1)
        .equals("cases.data.0.title", "Encerrado sem data");

    assert_a_date_is_given_once(&app, &f, &undated).await
}

async fn assert_a_date_is_given_once(app: &Application, f: &Fixture, undated: &LegalCase) -> laravel::Result<()> {
    let path = format!("/erp/juridico/cases/{}/encerramento", undated.id);
    app.put(&path)
        .acting_as(&f.admin_a)
        .from(LIST)
        .form([("closed_on", "2022-08-09")])
        .await
        .assert_redirect_to(LIST);
    let saved = LegalCase::find_or_fail(undated.id).await?;
    assert_eq!(saved.closed_on, Some(date(2022, 8, 9)));
    app.assert_database_has(
        "activity_log",
        json!({ "firm_id": f.firm_a.id, "action": "legal_case.updated", "subject_id": undated.id }),
    )
    .await;

    // The date is there now. The list doesn't change it again.
    app.put(&path)
        .acting_as(&f.admin_a)
        .from(LIST)
        .form([("closed_on", "2023-01-01")])
        .await
        .assert_redirect_to(LIST);
    let kept = LegalCase::find_or_fail(undated.id).await?;
    assert_eq!(kept.closed_on, Some(date(2022, 8, 9)));
    Ok(())
}

#[laravel::test]
async fn the_correction_refuses_impossible_dates_and_people_without_the_right(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let undated = undated_case(f.firm_a.id, "Encerrado sem data", "closed").await?;
    let path = format!("/erp/juridico/cases/{}/encerramento", undated.id);

    let tomorrow = today()?.tomorrow()?.to_string();
    for wrong in ["", "2020-05-03", tomorrow.as_str()] {
        app.put(&path)
            .acting_as(&f.admin_a)
            .form([("closed_on", wrong)])
            .await
            .assert_invalid(&["closed_on"]);
    }
    app.put(&path)
        .acting_as(&f.collaborator_a)
        .form([("closed_on", "2022-08-09")])
        .await
        .assert_forbidden();
    app.put(&path)
        .acting_as(&f.admin_b)
        .form([("closed_on", "2022-08-09")])
        .await
        .assert_not_found();
    app.get(LIST).acting_as(&f.collaborator_a).await.assert_forbidden();
    app.get("/erp/juridico/processos")
        .acting_as(&f.collaborator_a)
        .await
        .assert_inertia()
        .equals("missing_closing_dates", 0);

    assert!(LegalCase::find_or_fail(undated.id).await?.closed_on.is_none());
    Ok(())
}
