//! "Minhas horas" in weeks other than the current one, and the drafts that wait in them (#519).
use super::*;
use laravel::time::Timestamp;

/// Tuesday, 2026-12-22, in Brasília; still Monday there at 2 a.m. UTC.
const NOW: &str = "2026-12-22T15:00:00Z";

async fn page(app: &Application, user: &User, query: &str) -> Value {
    let response = app.get(format!("/erp/horas{query}")).acting_as(user).await;
    let page = response.assert_ok().assert_inertia();
    serde_json::to_value(&page.page().props).expect("props")
}

fn days(page: &Value) -> Vec<&str> {
    let entries = page["entries"].as_array().expect("entries");
    entries.iter().filter_map(|entry| entry["worked_on"].as_str()).collect()
}

async fn hours(app: &Application, f: &Fixture, worked: &[&str]) {
    for day in worked {
        create_http_entry(app, &f.autonomous, f.legal_case.id, day, "60")
            .await
            .assert_redirect();
    }
}

#[laravel::test]
async fn another_week_shows_its_own_hours(app: Application) -> laravel::Result<()> {
    let f = setup().await?;
    app.travel_to(NOW.parse::<Timestamp>().expect("instant"));
    hours(
        &app,
        &f,
        &["2026-12-13", "2026-12-14", "2026-12-20", "2026-12-21", "2026-12-27"],
    )
    .await;

    let current = page(&app, &f.autonomous, "").await;
    assert_eq!(current["week"], "2026-12-21");
    assert_eq!(days(&current), ["2026-12-27", "2026-12-21"]);
    // Any day of the week finds it, from its Monday to its Sunday.
    for day in ["2026-12-14", "2026-12-17", "2026-12-20"] {
        let earlier = page(&app, &f.autonomous, &format!("?semana={day}")).await;
        assert_eq!(earlier["week"], "2026-12-14", "{day}");
        assert_eq!(days(&earlier), ["2026-12-20", "2026-12-14"], "{day}");
    }
    for nonsense in ["?semana=", "?semana=2026-02-31", "?semana=9999-12-31", "?semana=amanha"] {
        assert_eq!(
            page(&app, &f.autonomous, nonsense).await["week"],
            "2026-12-21",
            "{nonsense}"
        );
    }
    Ok(())
}

#[laravel::test]
async fn drafts_of_earlier_weeks_are_announced_until_they_are_sent(app: Application) -> laravel::Result<()> {
    let f = setup().await?;
    app.travel_to(NOW.parse::<Timestamp>().expect("instant"));
    assert_eq!(page(&app, &f.autonomous, "").await["older_drafts"], Value::Null);
    hours(&app, &f, &["2026-12-01", "2026-12-16", "2026-12-21"]).await;

    let waiting = page(&app, &f.autonomous, "").await["older_drafts"].clone();
    assert_eq!(waiting, json!({"count":2,"minutes":120,"latest_on":"2026-12-16"}));
    // Seen from that week, only what is older still is announced.
    let earlier = page(&app, &f.autonomous, "?semana=2026-12-16").await;
    assert_eq!(
        earlier["older_drafts"],
        json!({"count":1,"minutes":60,"latest_on":"2026-12-01"})
    );
    let entry = earlier["entries"][0]["id"].as_i64().expect("id");
    app.post(format!("/erp/horas/{entry}/enviar"))
        .acting_as(&f.autonomous)
        .await
        .assert_redirect();
    let waiting = page(&app, &f.autonomous, "").await["older_drafts"].clone();
    assert_eq!(waiting, json!({"count":1,"minutes":60,"latest_on":"2026-12-01"}));
    // They are of the person, not of the firm.
    assert_eq!(page(&app, &f.admin, "").await["older_drafts"], Value::Null);
    Ok(())
}
