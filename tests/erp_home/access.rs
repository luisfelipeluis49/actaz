//! Permissions, tenancy, and what happens when one block fails.

use laravel::db;

use super::*;
use crate::common::members::member_with_permissions;

/// Every block that a permission can turn off, with the permissions it needs.
const BLOCKS: [(&str, &[&str]); 9] = [
    ("kpis.fatal_deadlines", &["law.cases.view"]),
    ("kpis.new_publications", &["law.publications.view"]),
    ("kpis.hours_week", &["timesheet.log", "law.cases.view"]),
    ("kpis.receivables_30d", &["finance.view"]),
    ("kpis.reviews_pending", &["law.cases.view"]),
    ("kpis.stalled_cases", &["law.cases.view"]),
    ("deadlines", &["law.cases.view"]),
    ("publications", &["law.publications.view"]),
    ("agenda", &["agenda.view"]),
];
const PERMISSIONS: [&str; 5] = [
    "law.cases.view",
    "law.publications.view",
    "timesheet.log",
    "finance.view",
    "agenda.view",
];

#[laravel::test]
async fn each_block_is_null_without_its_permission(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let everything = member_with_permissions(&office.firm, &PERMISSIONS).await?;
    let page = home(&app, &everything).await;
    for (block, _) in BLOCKS {
        assert!(page.prop(block).is_some_and(|value| !value.is_null()), "{block}");
    }

    for missing in PERMISSIONS {
        let kept: Vec<&str> = PERMISSIONS.into_iter().filter(|key| *key != missing).collect();
        let user = member_with_permissions(&office.firm, &kept).await?;
        let page = home(&app, &user).await;
        for (block, needs) in BLOCKS {
            let value = page.prop(block).expect("the prop is always there");
            assert_eq!(value.is_null(), needs.contains(&missing), "{block} without {missing}");
        }
    }
    Ok(())
}

#[laravel::test]
async fn an_empty_office_gets_zeros_and_empty_lists(app: Application) -> laravel::Result<()> {
    office(&app).await?;
    let (_, admin) = other_office().await?;

    home(&app, &admin)
        .await
        .equals("kpis.fatal_deadlines.count", 0)
        .equals("kpis.fatal_deadlines.next_date", Value::Null)
        .has_count("kpis.fatal_deadlines.days", 7)
        .has_count("kpis.new_publications.days", 7)
        .equals("kpis.hours_week.minutes", 0)
        .has_count("kpis.hours_week.days", 7)
        .equals(
            "kpis.receivables_30d",
            json!({ "amount_cents": 0, "overdue_cents": 0, "count": 0 }),
        )
        .has_count("deadlines", 0)
        .has_count("publications", 0)
        .has_count("agenda", 0);
    Ok(())
}

#[laravel::test]
async fn nothing_crosses_from_one_firm_to_another(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let (other_firm, other_admin) = other_office().await?;
    let ours = case(&office.firm, "Nosso processo", None).await?;
    let theirs = case(&other_firm, "Processo do outro escritório", None).await?;
    let our_deadline = deadline(&ours, "Nosso prazo", "2027-03-11").await?;
    let their_deadline = deadline(&theirs, "Prazo do outro escritório", "2027-03-11").await?;
    let our_publication = publication(&office.firm, "2027-03-10").await?;
    let their_publication = publication(&other_firm, "2027-03-10").await?;

    for (user, deadline_id, publication_id) in [
        (&office.admin, our_deadline.id, our_publication.id),
        (&other_admin, their_deadline.id, their_publication.id),
    ] {
        home(&app, user)
            .await
            .has_count("deadlines", 1)
            .equals("deadlines.0.id", deadline_id)
            .has_count("publications", 1)
            .equals("publications.0.id", publication_id)
            .equals("kpis.fatal_deadlines.count", 1)
            .equals("kpis.new_publications.count", 1);
    }
    Ok(())
}

/// Publications that cannot be read from the database break the blocks that read them, and only those. An unreadable
/// text breaks none (#519).
#[laravel::test]
async fn a_failing_block_is_reported_and_the_page_still_opens(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let broken = sealed_case(&office.firm, &office.admin, "Divórcio litigioso", None).await?;
    deadline(&broken, "Contestação", "2027-03-11").await?;
    let publication = publication(&office.firm, "2027-03-10").await?;
    db::query!("UPDATE legal_cases SET sealed_text = 'ilegível' WHERE id = {broken.id}")
        .update()
        .await?;
    db::query!("UPDATE publications SET sealed_content = 'ilegível' WHERE id = {publication.id}")
        .update()
        .await?;
    let response = app.get("/erp").acting_as(&office.admin).await;
    response.assert_ok().assert_nothing_reported();
    response.assert_inertia().has_count("publications", 1);

    db::query!("ALTER TABLE publications RENAME COLUMN sealed_content TO moved_content")
        .statement()
        .await?;
    let response = app.get("/erp").acting_as(&office.admin).await;
    response.assert_ok().assert_reported::<db::DatabaseError>();
    response
        .assert_inertia()
        .equals("publications", Value::Null)
        .has_count("deadlines", 1)
        .equals("deadlines.0.case.label", "Texto ilegível: fale com o suporte")
        .equals("kpis.fatal_deadlines.count", 1)
        .has_count("agenda", 0)
        .has("publication_ops.my_pending_reviews");
    Ok(())
}

#[laravel::test]
async fn the_greeting_follows_the_clock_in_sao_paulo(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let mut user = office.lawyer;
    laravel::model::update!(user {
        name: "  Helena Gammaro Gonçalves "
    })
    .await?;

    for (now, date, period) in [
        ("2027-03-10T07:59:00Z", "2027-03-10", "noite"),
        ("2027-03-10T08:00:00Z", "2027-03-10", "manha"),
        ("2027-03-10T14:59:00Z", "2027-03-10", "manha"),
        ("2027-03-10T15:00:00Z", "2027-03-10", "tarde"),
        ("2027-03-10T20:59:00Z", "2027-03-10", "tarde"),
        ("2027-03-10T21:00:00Z", "2027-03-10", "noite"),
        ("2027-03-11T02:59:00Z", "2027-03-10", "noite"),
    ] {
        app.travel_to(instant(now));
        let today = prop(&app, &user, "today").await;
        assert_eq!(
            today,
            json!({ "date": date, "period": period, "first_name": "Helena", "recess": false }),
            "{now}"
        );
    }
    Ok(())
}

#[laravel::test]
async fn the_greeting_leaves_out_a_title_before_the_name(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let mut user = office.lawyer;

    for (name, greeted) in [
        ("Dra. Helena Duarte", "Helena"),
        ("Prof. Dr. Rafael Nogueira", "Rafael"),
        ("Drauzio Prado", "Drauzio"),
        ("Dr.", "Dr."),
    ] {
        laravel::model::update!(user { name: name }).await?;
        assert_eq!(prop(&app, &user, "today.first_name").await, greeted);
    }
    Ok(())
}

#[laravel::test]
async fn the_date_line_knows_when_procedural_deadlines_do_not_run(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;

    // Midday in São Paulo on the day before, the first and the last day of the CPC Art. 220 window, and the day after.
    for (now, recess) in [
        ("2026-12-19T15:00:00Z", false),
        ("2026-12-20T15:00:00Z", true),
        ("2027-01-20T15:00:00Z", true),
        ("2027-01-21T15:00:00Z", false),
    ] {
        app.travel_to(instant(now));
        assert_eq!(prop(&app, &office.admin, "today.recess").await, recess, "{now}");
    }
    Ok(())
}

#[laravel::test]
async fn the_page_is_private_and_needs_a_login(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;

    app.get("/erp").await.assert_redirect();
    app.get("/erp")
        .acting_as(&office.admin)
        .await
        .assert_ok()
        .assert_header("cache-control", "private, no-store");
    Ok(())
}
