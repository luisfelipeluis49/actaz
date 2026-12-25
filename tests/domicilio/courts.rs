//! Whose holidays the deadline of a communication counts (#519). The case is a criminal one in Santos, where 26/01 is a
//! holiday, so the holiday of the wrong place would make the date late.

use super::*;

struct Sent {
    organ: &'static str,
    court: Option<&'static str>,
    on: &'static str,
    days: Option<i64>,
}

fn sent(organ: &'static str, court: &'static str, on: &'static str, days: i64) -> Sent {
    Sent {
        organ,
        court: Some(court),
        on,
        days: Some(days),
    }
}

/// The deadline of each communication, in the order they were given.
async fn deadlines_of(
    app: &Application,
    w: &World,
    all: &[Sent],
    today: civil::Date,
) -> laravel::Result<Vec<Deadline>> {
    let items = all.iter().enumerate().map(|(index, sent)| {
        let mut item = item(&format!("C-{index}"), "INTIMACAO", &format!("{}T12:00:00Z", sent.on), 0);
        item["varaJudicial"] = json!(sent.organ);
        item["tribunalOrigem"] = json!(sent.court);
        item["prazo"] = json!(sent.days);
        item
    });
    w.fake.set_items(items.collect());
    app.travel_to(instant(&format!("{today}T15:00:00Z")));
    sync(w, today).await;
    let mut found = Vec::new();
    for index in 0..all.len() {
        let communication = communication(&format!("C-{index}")).await;
        found.push(Deadline::find_or_fail(communication.deadline_id.expect("a deadline")).await?);
    }
    Ok(found)
}

async fn criminal_case_in_santos(w: &World) -> laravel::Result<LegalCase> {
    let mut case = w.case_a.clone();
    update!(case {
        practice_area: Some("direito-penal".to_string()),
        district: Some("Santos".to_string())
    })
    .await?;
    Ok(case)
}

/// Sent Mon 11/01/2027, so tacit on Thu 21/01; five days, 22 to Tue 26/01. In Santos that day is a holiday: Wed 27/01.
#[laravel::test]
async fn an_act_of_the_tribunal_does_not_get_the_holidays_of_the_comarca(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    criminal_case_in_santos(&w).await?;
    let organs = [
        ("1ª Vara Criminal", date(2027, 1, 27)),
        ("3ª Câmara", date(2027, 1, 26)),
        ("2ª Turma Recursal do Juizado Especial", date(2027, 1, 26)),
        ("Secretaria", date(2027, 1, 26)),
    ];
    let all = organs.map(|(organ, _)| sent(organ, "TJSP", "2027-01-11", 5));
    let found = deadlines_of(&app, &w, &all, date(2027, 1, 22)).await?;
    for (deadline, (organ, fatal)) in found.iter().zip(organs) {
        assert_eq!(deadline.fatal_deadline, fatal, "{organ}");
    }
    Ok(())
}

/// Tacit on Wed 07/07/2027; two days, 08 and Fri 09/07, a holiday of the state of São Paulo and not of Brasília.
#[laravel::test]
async fn an_act_of_the_stj_counts_at_the_stj(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let mut case = criminal_case_in_santos(&w).await?;
    let all = [
        sent("1ª Vara Criminal", "TJSP", "2027-06-27", 2),
        sent("5ª Turma", "STJ", "2027-06-27", 2),
    ];
    let found = deadlines_of(&app, &w, &all, date(2027, 7, 8)).await?;
    assert_eq!(
        found.iter().map(|deadline| deadline.fatal_deadline).collect::<Vec<_>>(),
        [date(2027, 7, 12), date(2027, 7, 9)]
    );

    // The communication names no court, and the case is at a superior one.
    update!(case {
        instance: Some("superior".to_string())
    })
    .await?;
    let communication = communication("C-0").await;
    let mut nameless = communication.clone();
    update!(nameless { court_name: None }).await?;
    let court = app::services::domicilio::counting::court_of(&nameless, Some(&case)).await?;
    assert_eq!(court.code(), None);
    Ok(())
}

/// The court sent no term: the shortest one of the CPP is two days (arts. 382 and 619), and the title says so. Tacit on
/// Thu 18/03/2027: Fri 19 and Sat 20/03, so Mon 22/03.
#[laravel::test]
async fn a_criminal_act_without_a_term_gets_two_days(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    criminal_case_in_santos(&w).await?;
    let all = [Sent {
        organ: "1ª Vara Criminal",
        court: Some("TJSP"),
        on: "2027-03-08",
        days: None,
    }];
    let found = deadlines_of(&app, &w, &all, date(2027, 3, 19)).await?;
    assert_eq!(found[0].fatal_deadline, date(2027, 3, 22));
    assert!(
        found[0].title.contains("prazo provisório de 2 dias"),
        "{}",
        found[0].title
    );
    Ok(())
}

/// Tacit on Thu 21/01/2027; four days, 22 to Mon 25/01, a holiday of the city of São Paulo, where the case is. An act of
/// another comarca, such as in a carta precatória, does not get it, also when the name of the tribunal has the city.
#[laravel::test]
async fn an_act_of_another_comarca_does_not_get_the_holidays_of_the_case(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let mut case = criminal_case_in_santos(&w).await?;
    update!(case {
        district: Some("São Paulo".to_string())
    })
    .await?;
    let organs = [
        ("1ª Vara Criminal", date(2027, 1, 26)),
        ("2ª Vara Criminal de Santos", date(2027, 1, 25)),
        ("1ª Vara Criminal da Comarca de São Paulo", date(2027, 1, 26)),
        (
            "1ª Vara de Santos - Tribunal de Justiça de São Paulo",
            date(2027, 1, 25),
        ),
    ];
    let all = organs.map(|(organ, _)| sent(organ, "TJSP", "2027-01-11", 4));
    let found = deadlines_of(&app, &w, &all, date(2027, 1, 22)).await?;
    for (deadline, (organ, fatal)) in found.iter().zip(organs) {
        assert_eq!(deadline.fatal_deadline, fatal, "{organ}");
    }
    Ok(())
}

/// A civil count for an act of the vara da infância is stored with its warning: the ECA counts calendar days.
#[laravel::test]
async fn an_act_of_the_vara_da_infancia_is_stored_with_a_warning(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let all = [sent("Vara da Infância e da Juventude", "TJSP", "2027-01-11", 5)];
    let found = deadlines_of(&app, &w, &all, date(2027, 1, 22)).await?;
    let stored = found[0].calculation.as_ref().expect("a stored count").to_string();
    assert!(stored.contains("Art. 152, § 2º, da Lei 8.069/1990"), "{stored}");
    Ok(())
}
