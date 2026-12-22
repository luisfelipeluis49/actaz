//! "Intimações" and the indicator of new publications.

use laravel::model::update;

use super::*;

const INBOX: &str = "/erp/juridico/publicacoes";

async fn inbox_ids(app: &Application, user: &User) -> Vec<Value> {
    let inbox = app.get(INBOX).acting_as(user).await.assert_inertia();
    each(inbox.prop("publications.data").expect("the inbox"), "id")
}

/// Six rows of the inbox, plus one dismissed and one processed. The first two share their date.
async fn seed_inbox(firm: &Firm) -> laravel::Result<()> {
    for available in [
        "2027-03-10",
        "2027-03-10",
        "2027-03-04",
        "2027-03-03",
        "2027-02-01",
        "2027-01-15",
    ] {
        publication(firm, available).await?;
    }
    for status in ["dismissed", "processed"] {
        let mut handled = publication(firm, "2027-03-10").await?;
        update!(handled { status: status }).await?;
    }
    Ok(())
}

#[laravel::test]
async fn the_first_three_rows_of_the_inbox_are_listed(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    seed_inbox(&office.firm).await?;

    let listed = prop(&app, &office.lawyer, "publications").await;

    assert_eq!(
        each(&listed, "published_on"),
        ["2027-03-10", "2027-03-10", "2027-03-04"]
    );
    assert_eq!(each(&listed, "id"), inbox_ids(&app, &office.lawyer).await[..3]);
    Ok(())
}

#[laravel::test]
async fn an_entry_shows_what_the_inbox_shows(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let mut opened = publication(&office.firm, "2027-03-09").await?;
    update!(opened {
        seen_at: Some(laravel::now().timestamp())
    })
    .await?;
    let fresh = publication(&office.firm, "2027-03-10").await?;

    let listed = prop(&app, &office.lawyer, "publications").await;

    assert_eq!(
        listed[0],
        json!({
            "id": fresh.id,
            "case_label": CASE_NUMBER,
            "court": "TJSP",
            "kind": "Intimação",
            "published_on": "2027-03-10",
            "is_new": true,
            "href": format!("{INBOX}/{}", fresh.id),
        })
    );
    assert_eq!(each(&listed, "is_new"), [true, false]);
    Ok(())
}

#[laravel::test]
async fn a_publication_without_a_number_is_named_after_its_case(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let case = case(&office.firm, "Ação de cobrança", None).await?;
    let mut linked = publication(&office.firm, "2027-03-10").await?;
    update!(linked {
        case_number: None,
        legal_case_id: Some(case.id),
        status: "matched"
    })
    .await?;
    let mut unlinked = publication(&office.firm, "2027-03-09").await?;
    update!(unlinked { case_number: None }).await?;

    let listed = prop(&app, &office.lawyer, "publications").await;

    assert_eq!(each(&listed, "case_label"), [json!("Ação de cobrança"), Value::Null]);
    Ok(())
}

#[laravel::test]
async fn the_indicator_counts_the_novas_of_the_inbox(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    seed_inbox(&office.firm).await?;
    let mut opened = publication(&office.firm, "2027-03-08").await?;
    update!(opened {
        seen_at: Some(laravel::now().timestamp())
    })
    .await?;

    let new = prop(&app, &office.lawyer, "kpis.new_publications").await;

    // Three of the six are older than the series; the count takes them all.
    let days = [1, 0, 0, 0, 0, 0, 2];
    assert_eq!(new["count"], 6);
    assert_eq!(each(&new["days"], "count"), days);
    assert_eq!(new["days"][0]["date"], "2027-03-04");
    assert_eq!(new["days"][6]["date"], "2027-03-10");

    let inbox = app.get(INBOX).acting_as(&office.lawyer).await.assert_inertia();
    inbox.satisfies("counts", |counts: Vec<Value>| {
        counts.iter().any(|row| row["key"] == "new" && row["count"] == 6)
    });
    Ok(())
}

#[laravel::test]
async fn publications_of_a_sealed_case_show_only_to_those_who_see_the_case(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let sealed = sealed_case(&office.firm, &office.admin, "Divórcio litigioso", Some(CASE_NUMBER)).await?;
    let mut linked = publication(&office.firm, "2027-03-10").await?;
    update!(linked {
        legal_case_id: Some(sealed.id),
        status: "matched"
    })
    .await?;
    linked.sync_sealing().await?;

    home(&app, &office.lawyer)
        .await
        .has_count("publications", 0)
        .equals("kpis.new_publications.count", 0);
    home(&app, &office.admin)
        .await
        .has_count("publications", 1)
        .equals("publications.0.case_label", CASE_NUMBER)
        .equals("kpis.new_publications.count", 1);
    Ok(())
}
