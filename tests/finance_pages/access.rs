use super::*;
use crate::common::members::member_with_permissions;

#[laravel::test]
async fn people_without_finance_view_are_refused_on_both_pages(app: Application) -> laravel::Result<()> {
    for login in ["supervisionado", "autonomo", "colaborador"] {
        let user = user(login).await?;
        for url in [BILLING, OVERVIEW] {
            app.get(url).acting_as(&user).await.assert_status(403);
        }
    }
    for url in [BILLING, OVERVIEW] {
        app.get(url).await.assert_redirect();
    }
    Ok(())
}

#[laravel::test]
async fn a_supervised_lawyer_who_only_views_sees_no_unbilled_or_restricted_data(
    app: Application,
) -> laravel::Result<()> {
    let books = books().await?;
    let supervised = user("supervisionado").await?;
    grant(books.firm.id, supervised.id, "finance.view").await?;
    query!("UPDATE legal_cases SET confidentiality_level='confidencial' WHERE id={books.case_c}")
        .update()
        .await?;

    let props = page(&app, &supervised, &format!("{BILLING}?pending=true")).await?;
    assert_eq!(props["can_manage"], false);
    assert_eq!(props["filters"]["pending"], Value::Null);
    let listing = &props["listing"];
    assert_eq!(listing["case_count"], 2);
    // The sealed case and the confidential one, summed together.
    assert_eq!(listing["restricted"]["count"], 2);
    assert_eq!(listing["restricted"]["figures"]["open_cents"], "415400");
    for key in ["minutes", "time_cents", "expense_cents"] {
        assert_eq!(listing["totals"][key], Value::Null, "{key}");
        assert_eq!(listing["rows"][0]["figures"][key], Value::Null, "{key}");
        assert_eq!(listing["restricted"]["figures"][key], Value::Null, "{key}");
    }
    let text = props.to_string();
    for hidden in ["Sigilosa", "Cliente Secreto", "Ação Gama", "987613"] {
        assert!(!text.contains(hidden), "{hidden} leaked");
    }
    let ids = listing["rows"].as_array().expect("rows");
    assert!(
        ids.iter()
            .all(|row| row["case_id"] != books.sealed && row["case_id"] != books.case_c)
    );
    Ok(())
}

#[laravel::test]
async fn sealed_cases_are_restricted_even_for_the_administrator(app: Application) -> laravel::Result<()> {
    let books = books().await?;
    let text = page(&app, &books.admin, BILLING).await?.to_string();
    for hidden in ["Sigilosa", "Cliente Secreto", "987613"] {
        assert!(!text.contains(hidden), "{hidden} leaked");
    }
    Ok(())
}

#[laravel::test]
async fn another_firm_sees_none_of_these_books(app: Application) -> laravel::Result<()> {
    let books = books().await?;
    let other = Firm::factory().create().await?;
    let outsider = member_with_permissions(&other, &["finance.view", "finance.manage", "law.cases.view"]).await?;

    let billing = page(&app, &outsider, BILLING).await?;
    assert_eq!(billing["listing"]["case_count"], 0);
    assert_eq!(billing["listing"]["restricted"], Value::Null);
    assert_eq!(billing["listing"]["totals"]["invoiced_cents"], "0");
    let overview = page(&app, &outsider, OVERVIEW).await?;
    assert_eq!(overview["receivable"]["open_cents"], "0");
    assert_eq!(overview["cash"]["today_cents"], "0");
    assert_eq!(overview["pending_lines"], Value::Array(Vec::new()));

    app.get(format!("{BILLING}?client_id={}", books.client))
        .acting_as(&outsider)
        .await
        .assert_status(404);
    Ok(())
}

/// The empty state's "Ir para Processos" is offered only to who may open that list.
#[laravel::test]
async fn finance_view_alone_opens_no_case_list_and_names_no_case(app: Application) -> laravel::Result<()> {
    let books = books().await?;
    let viewer = member_with_permissions(&books.firm, &["finance.view"]).await?;
    app.get("/erp/juridico/processos")
        .acting_as(&viewer)
        .await
        .assert_status(403);
    let props = page(&app, &viewer, BILLING).await?;
    assert_eq!(props["listing"]["case_count"], 0);
    assert_eq!(props["listing"]["restricted"]["count"], 4);
    let permissions = props["auth"]["permissions"].as_array().expect("permissions");
    assert!(permissions.iter().all(|permission| permission != "law.cases.view"));
    Ok(())
}
