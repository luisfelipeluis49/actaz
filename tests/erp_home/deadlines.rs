//! "Próximos prazos" and the fatal-deadline indicator.

use app::models::CaseMember;
use laravel::model::update;

use super::*;

#[laravel::test]
async fn the_six_nearest_open_deadlines_are_listed_overdue_first(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let case = case(&office.firm, "Ação de cobrança", None).await?;
    for (title, fatal) in [
        ("sétimo", "2027-04-15"),
        ("quarto", "2027-03-12"),
        ("segundo", "2027-03-09"),
        ("sexto", "2027-03-30"),
        ("primeiro", "2027-02-01"),
        ("terceiro", "2027-03-10"),
        ("quinto", "2027-03-20"),
    ] {
        deadline(&case, title, fatal).await?;
    }
    let closed_at = Some(laravel::now().timestamp());
    let mut completed = deadline(&case, "cumprido", "2027-03-11").await?;
    update!(completed {
        completed_at: closed_at
    })
    .await?;
    let mut cancelled = deadline(&case, "cancelado", "2027-03-11").await?;
    update!(cancelled {
        cancelled_at: closed_at
    })
    .await?;

    let listed = prop(&app, &office.lawyer, "deadlines").await;

    assert_eq!(
        each(&listed, "title"),
        ["primeiro", "segundo", "terceiro", "quarto", "quinto", "sexto"]
    );
    Ok(())
}

#[laravel::test]
async fn an_entry_carries_its_case_dates_and_links(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let numbered = case(&office.firm, "Ação de cobrança", Some(CASE_NUMBER)).await?;
    let unnumbered = case(&office.firm, "Consultoria societária", None).await?;
    let first = deadline(&numbered, "Contestação", "2027-03-12").await?;
    deadline(&unnumbered, "Parecer", "2027-03-15").await?;

    let listed = prop(&app, &office.lawyer, "deadlines").await;

    assert_eq!(
        listed[0],
        json!({
            "id": first.id,
            "title": "Contestação",
            "case": { "id": numbered.id, "label": CASE_NUMBER, "is_sealed": false },
            "fatal_date": "2027-03-12",
            "internal_date": "2027-03-10",
            "days_left": 2,
            "state": "warning",
            "needs_assignee": false,
            "href": format!("/erp/juridico/prazos/{}", first.id),
        })
    );
    assert_eq!(listed[1]["case"]["label"], "Consultoria societária");
    Ok(())
}

#[laravel::test]
async fn the_state_is_the_urgency_of_the_prazos_page(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let case = case(&office.firm, "Ação de cobrança", Some(CASE_NUMBER)).await?;
    // The fifth business day after 10/03/2027 is 17/03/2027.
    for fatal in ["2027-03-09", "2027-03-10", "2027-03-11", "2027-03-17", "2027-03-18"] {
        deadline(&case, "Prazo", fatal).await?;
    }

    let listed = prop(&app, &office.lawyer, "deadlines").await;
    let prazos = app.get("/erp/juridico/prazos").acting_as(&office.lawyer).await;
    let prazos = prazos.assert_inertia();
    let prazos = prazos.prop("deadlines").expect("the Prazos list");

    assert_eq!(each(&listed, "id"), each(prazos, "id"));
    assert_eq!(
        each(prazos, "urgency"),
        ["overdue", "today", "upcoming", "upcoming", "later"]
    );
    assert_eq!(each(&listed, "state"), ["overdue", "fatal", "warning", "warning", "ok"]);
    assert_eq!(each(&listed, "days_left"), [-1, 0, 1, 7, 8]);
    Ok(())
}

#[laravel::test]
async fn the_day_changes_at_midnight_in_sao_paulo(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let case = case(&office.firm, "Ação de cobrança", None).await?;
    deadline(&case, "Contestação", "2027-03-10").await?;

    // 23:30 on the 10th in São Paulo, already the 11th in UTC.
    app.travel_to(instant("2027-03-11T02:30:00Z"));
    home(&app, &office.lawyer)
        .await
        .equals("today.date", "2027-03-10")
        .equals("deadlines.0.state", "fatal")
        .equals("deadlines.0.days_left", 0)
        .equals("kpis.fatal_deadlines.count", 1)
        .equals("kpis.fatal_deadlines.overdue", 0);

    app.travel_to(instant("2027-03-11T03:00:00Z"));
    home(&app, &office.lawyer)
        .await
        .equals("today.date", "2027-03-11")
        .equals("deadlines.0.state", "overdue")
        .equals("deadlines.0.days_left", -1)
        .equals("kpis.fatal_deadlines.count", 0)
        .equals("kpis.fatal_deadlines.overdue", 1);
    Ok(())
}

#[laravel::test]
async fn deadlines_of_restricted_cases_show_only_to_those_who_see_the_case(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let sealed = sealed_case(&office.firm, &office.admin, "Divórcio litigioso", Some(CASE_NUMBER)).await?;
    let mut confidential = case(&office.firm, "Fusão sigilosa", None).await?;
    update!(confidential {
        confidentiality_level: "confidencial"
    })
    .await?;
    deadline(&sealed, "Contestação do divórcio", "2027-03-11").await?;
    deadline(&confidential, "Due diligence", "2027-03-12").await?;

    let outsider = home(&app, &office.lawyer).await;
    outsider
        .has_count("deadlines", 0)
        .equals("kpis.fatal_deadlines.count", 0)
        .equals("kpis.fatal_deadlines.next_date", Value::Null);

    CaseMember::add(office.firm.id, sealed.id, office.lawyer.id, Some(office.admin.id)).await?;
    home(&app, &office.lawyer)
        .await
        .has_count("deadlines", 1)
        .equals("deadlines.0.case.label", CASE_NUMBER)
        .equals("deadlines.0.case.is_sealed", true)
        .equals("kpis.fatal_deadlines.count", 1);
    home(&app, &office.admin).await.has_count("deadlines", 2);
    Ok(())
}
