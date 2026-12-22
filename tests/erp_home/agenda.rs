//! "Agenda de hoje", da semana and do mês: the user's own items, as the agenda page has them.

use app::models::{Appointment, ExpertExamination, Hearing, Task};
use laravel::model::update;

use super::*;
use crate::common::members::member_with_permissions;

async fn appointment(owner: &User, firm: &Firm, title: &str, period: (&str, &str)) -> laravel::Result<Appointment> {
    create!(Appointment::factory() {
        firm_id: firm.id,
        title: title,
        area: "crm",
        responsible_user_id: Some(owner.id),
        starts_at: instant(period.0),
        ends_at: instant(period.1),
    })
    .await
}

async fn task(owner: &User, firm: &Firm, title: &str, due_on: &str) -> laravel::Result<Task> {
    create!(Task::factory() {
        firm_id: firm.id,
        title: title,
        assignee_id: Some(owner.id),
        due_on: Some(date(due_on)),
    })
    .await
}

async fn hearing(owner: &User, case: &LegalCase, starts_at: &str, status: &str) -> laravel::Result<Hearing> {
    create!(Hearing::factory() {
        firm_id: case.firm_id,
        legal_case_id: case.id,
        responsible_user_id: Some(owner.id),
        starts_at: instant(starts_at),
        status: status,
    })
    .await
}

async fn assigned_deadline(owner: &User, case: &LegalCase, title: &str, fatal: &str) -> laravel::Result<Deadline> {
    let mut assigned = deadline(case, title, fatal).await?;
    update!(assigned {
        assignee_id: Some(owner.id)
    })
    .await?;
    Ok(assigned)
}

/// What `seed_full_day` leaves on the agenda, in its order.
const KINDS_OF_THE_DAY: [&str; 6] = [
    "fatal_deadline",
    "task",
    "appointment",
    "hearing",
    "appointment",
    "examination",
];

async fn seed_full_day(owner: &User, firm: &Firm, case: &LegalCase) -> laravel::Result<()> {
    appointment(
        owner,
        firm,
        "Reunião com cliente",
        ("2027-03-10T17:00:00Z", "2027-03-10T18:00:00Z"),
    )
    .await?;
    hearing(owner, case, "2027-03-10T12:30:00Z", "scheduled").await?;
    let mut all_day = appointment(owner, firm, "Plantão", ("2027-03-10T03:00:00Z", "2027-03-11T02:59:00Z")).await?;
    update!(all_day { all_day: true }).await?;
    create!(ExpertExamination::factory() {
        firm_id: firm.id,
        legal_case_id: case.id,
        responsible_user_id: Some(owner.id),
        expert_name: "Dra. Perita",
        examination_at: Some(instant("2027-03-10T19:00:00Z")),
        examination_place: Some("Rua Exemplo, 100".to_owned()),
    })
    .await?;
    task(owner, firm, "Revisar minuta", "2027-03-10").await?;
    assigned_deadline(owner, case, "Contestação", "2027-03-10").await?;
    Ok(())
}

#[laravel::test]
async fn the_day_has_the_items_and_the_order_of_the_agenda_page(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let case = case(&office.firm, "Ação de cobrança", None).await?;
    seed_full_day(&office.lawyer, &office.firm, &case).await?;
    // Someone else's day, and the user's own yesterday and tomorrow.
    seed_full_day(&office.admin, &office.firm, &case).await?;
    task(&office.lawyer, &office.firm, "Ontem", "2027-03-09").await?;
    task(&office.lawyer, &office.firm, "Amanhã", "2027-03-11").await?;

    let day = prop(&app, &office.lawyer, "agenda").await;

    assert_eq!(
        each(&day, "title"),
        [
            "Prazo fatal: Contestação",
            "Revisar minuta",
            "Plantão",
            "Audiência de conciliação/mediação",
            "Reunião com cliente",
            "Perícia — Dra. Perita",
        ]
    );
    let page = "/erp/juridico/agenda?area=all&view=list&assignee=me&from=2027-03-10&to=2027-03-10";
    let page = app.get(page).acting_as(&office.lawyer).await.assert_inertia();
    assert_eq!(each(&day, "id"), each(page.prop("items").expect("the agenda"), "id"));
    Ok(())
}

#[laravel::test]
async fn times_carry_the_sao_paulo_offset_and_untimed_items_have_none(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let case = case(&office.firm, "Ação de cobrança", Some(CASE_NUMBER)).await?;
    seed_full_day(&office.lawyer, &office.firm, &case).await?;

    let day = prop(&app, &office.lawyer, "agenda").await;

    assert_eq!(
        day[3],
        json!({
            "id": day[3]["id"],
            "kind": "hearing",
            "title": "Audiência de conciliação/mediação",
            "date": "2027-03-10",
            "starts_at": "2027-03-10T09:30:00-03:00",
            "ends_at": null,
            "location": "Videoconferência",
            "case_label": "Ação de cobrança",
            "done": false,
            "href": format!("/erp/juridico/cases/{}", case.id),
        })
    );
    let none = Value::Null;
    let starts = each(&day, "starts_at");
    assert_eq!(starts[..3], [none.clone(), none.clone(), none]);
    assert_eq!(starts[4..], ["2027-03-10T14:00:00-03:00", "2027-03-10T16:00:00-03:00"]);
    assert_eq!(day[4]["ends_at"], "2027-03-10T15:00:00-03:00");
    assert_eq!(day[5]["location"], "Rua Exemplo, 100");
    assert_eq!(each(&day, "kind"), KINDS_OF_THE_DAY);
    Ok(())
}

#[laravel::test]
async fn titles_say_what_the_agenda_page_shows_with_badges(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let (lawyer, firm) = (&office.lawyer, &office.firm);
    let case = case(firm, "Ação de cobrança", None).await?;
    assigned_deadline(lawyer, &case, "Réplica", "2027-03-12").await?; // internal date today
    let mut same_day = assigned_deadline(lawyer, &case, "Apelação", "2027-03-10").await?;
    update!(same_day {
        soft_deadline: date("2027-03-10")
    })
    .await?;
    create!(ExpertExamination::factory() {
        firm_id: firm.id,
        legal_case_id: case.id,
        responsible_user_id: Some(lawyer.id),
        expert_name: "Dra. Perita",
        report_due_on: Some(date("2027-03-10")),
    })
    .await?;
    hearing(lawyer, &case, "2027-03-10T13:00:00Z", "postponed").await?;
    hearing(lawyer, &case, "2027-03-10T14:00:00Z", "cancelled").await?;

    let day = prop(&app, lawyer, "agenda").await;

    assert_eq!(
        each(&day, "title"),
        [
            "Prazo interno: Réplica",
            "Prazo fatal: Apelação",
            "Prazo do laudo pericial: Perícia — Dra. Perita",
            "Audiência de conciliação/mediação (adiada)",
        ]
    );
    assert_eq!(each(&day, "kind")[..2], ["internal_deadline", "fatal_deadline"]);
    Ok(())
}

/// The items, the period that was understood and the last day it covers.
async fn agenda_of(app: &Application, user: &User, span: &str) -> [Value; 3] {
    let page = app.get(format!("/erp?agenda={span}")).acting_as(user).await;
    let page = page.assert_ok().assert_inertia();
    ["agenda", "agenda_span", "agenda_until"].map(|name| page.prop(name).cloned().expect("a prop of Início"))
}

#[laravel::test]
async fn the_agenda_looks_a_week_or_a_month_ahead_when_asked(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let (lawyer, firm) = (&office.lawyer, &office.firm);
    for (title, due_on) in [
        ("Dia 9", "2027-03-09"),
        ("Dia 10", "2027-03-10"),
        ("Dia 16", "2027-03-16"),
        ("Dia 17", "2027-03-17"),
        ("Dia 8 de abril", "2027-04-08"),
        ("Dia 9 de abril", "2027-04-09"),
    ] {
        task(lawyer, firm, title, due_on).await?;
    }

    for (span, answered, last_day, titles) in [
        ("semana", "semana", "2027-03-16", vec!["Dia 10", "Dia 16"]),
        (
            "mes",
            "mes",
            "2027-04-08",
            vec!["Dia 10", "Dia 16", "Dia 17", "Dia 8 de abril"],
        ),
        ("hoje", "hoje", "2027-03-10", vec!["Dia 10"]),
        ("inventado", "hoje", "2027-03-10", vec!["Dia 10"]),
    ] {
        let [items, answer, until] = agenda_of(&app, lawyer, span).await;
        assert_eq!([answer, until], [answered, last_day]);
        assert_eq!(each(&items, "title"), titles, "{span}");
    }
    Ok(())
}

#[laravel::test]
async fn a_longer_agenda_has_both_dates_of_a_deadline_on_their_days(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let (lawyer, firm) = (&office.lawyer, &office.firm);
    let case = case(firm, "Ação de cobrança", None).await?;
    assigned_deadline(lawyer, &case, "Réplica", "2027-03-12").await?; // internal date today

    let [items, ..] = agenda_of(&app, lawyer, "semana").await;

    assert_eq!(
        each(&items, "title"),
        ["Prazo interno: Réplica", "Prazo fatal: Réplica"]
    );
    assert_eq!(each(&items, "date"), ["2027-03-10", "2027-03-12"]);
    Ok(())
}

#[laravel::test]
async fn an_appointment_under_way_since_yesterday_opens_the_timed_part_of_today(
    app: Application,
) -> laravel::Result<()> {
    let office = office(&app).await?;
    let (lawyer, firm) = (&office.lawyer, &office.firm);
    appointment(lawyer, firm, "Virada", ("2027-03-10T02:00:00Z", "2027-03-10T16:00:00Z")).await?;
    appointment(lawyer, firm, "Cedo", ("2027-03-10T10:00:00Z", "2027-03-10T11:00:00Z")).await?;
    task(lawyer, firm, "Revisar minuta", "2027-03-10").await?;

    let day = prop(&app, lawyer, "agenda").await;

    assert_eq!(each(&day, "title"), ["Revisar minuta", "Virada", "Cedo"]);
    assert_eq!(day[1]["date"], "2027-03-10");
    assert_eq!(day[1]["starts_at"], "2027-03-09T23:00:00-03:00");
    Ok(())
}

#[laravel::test]
async fn an_appointment_leads_to_its_own_week_of_the_agenda(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let (lawyer, firm) = (&office.lawyer, &office.firm);
    appointment(
        lawyer,
        firm,
        "Reunião",
        ("2027-03-31T13:00:00Z", "2027-03-31T14:00:00Z"),
    )
    .await?;

    let [items, ..] = agenda_of(&app, lawyer, "mes").await;

    assert_eq!(items[0]["href"], "/erp/crm/agenda?view=week&week=2027-03-31");
    Ok(())
}

#[laravel::test]
async fn done_follows_the_record_or_the_end_of_the_appointment(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let (lawyer, firm) = (&office.lawyer, &office.firm);
    let case = case(firm, "Ação de cobrança", None).await?;
    let mut finished = task(lawyer, firm, "Protocolar", "2027-03-10").await?;
    update!(finished { status: "done" }).await?;
    task(lawyer, firm, "Revisar minuta", "2027-03-10").await?;
    // It is 12:00: this hearing is over, but nobody recorded its outcome.
    hearing(lawyer, &case, "2027-03-10T11:00:00Z", "scheduled").await?;
    hearing(lawyer, &case, "2027-03-10T12:00:00Z", "held").await?;
    appointment(lawyer, firm, "Café", ("2027-03-10T14:00:00Z", "2027-03-10T15:00:00Z")).await?;
    appointment(
        lawyer,
        firm,
        "Reunião",
        ("2027-03-10T14:30:00Z", "2027-03-10T15:30:00Z"),
    )
    .await?;

    let day = prop(&app, lawyer, "agenda").await;

    assert_eq!(each(&day, "done"), [true, false, false, true, true, false]);
    Ok(())
}

#[laravel::test]
async fn the_day_runs_from_midnight_to_midnight_in_sao_paulo(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let (lawyer, firm) = (&office.lawyer, &office.firm);
    // Ends as the day begins, crosses into it, and is the last thing in it.
    appointment(lawyer, firm, "Ontem", ("2027-03-10T01:00:00Z", "2027-03-10T03:00:00Z")).await?;
    appointment(lawyer, firm, "Virada", ("2027-03-10T02:00:00Z", "2027-03-10T04:00:00Z")).await?;
    appointment(lawyer, firm, "Última", ("2027-03-11T02:30:00Z", "2027-03-11T03:30:00Z")).await?;
    appointment(lawyer, firm, "Amanhã", ("2027-03-11T03:00:00Z", "2027-03-11T04:00:00Z")).await?;

    // 23:30 on the 10th in São Paulo.
    app.travel_to(instant("2027-03-11T02:30:00Z"));
    let day = prop(&app, lawyer, "agenda").await;

    assert_eq!(each(&day, "title"), ["Virada", "Última"]);
    assert_eq!(day[0]["starts_at"], "2027-03-09T23:00:00-03:00");
    assert_eq!(day[1]["ends_at"], "2027-03-11T00:30:00-03:00");
    Ok(())
}

#[laravel::test]
async fn case_items_need_the_case_permission_and_a_visible_case(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let firm = &office.firm;
    let without_cases = member_with_permissions(firm, &["agenda.view"]).await?;
    let open = case(firm, "Ação de cobrança", None).await?;
    let sealed = sealed_case(firm, &office.admin, "Divórcio litigioso", None).await?;
    for (owner, case) in [
        (&without_cases, &open),
        (&office.lawyer, &sealed),
        (&office.admin, &sealed),
    ] {
        assigned_deadline(owner, case, "Contestação", "2027-03-10").await?;
        hearing(owner, case, "2027-03-10T13:00:00Z", "scheduled").await?;
        let mut linked = task(owner, firm, "Ligada ao processo", "2027-03-10").await?;
        update!(linked {
            legal_case_id: Some(case.id)
        })
        .await?;
        task(owner, firm, "Avulsa", "2027-03-10").await?;
    }

    for hidden_from in [&without_cases, &office.lawyer] {
        let day = prop(&app, hidden_from, "agenda").await;
        assert_eq!(each(&day, "title"), ["Avulsa"]);
    }
    let day = prop(&app, &office.admin, "agenda").await;
    assert_eq!(day.as_array().map(Vec::len), Some(4));
    assert_eq!(day[0]["case_label"], "Divórcio litigioso");
    Ok(())
}
