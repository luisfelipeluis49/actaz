use super::*;

/// The row of one case in the listing.
fn row(listing: &Value, case_id: i64) -> &Value {
    listing["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .find(|row| row["case_id"] == case_id)
        .expect("case row")
}

/// Minutes, unbilled time and expenses, then invoiced, received and open.
fn figures(values: &Value) -> (Option<i64>, [Option<i64>; 5]) {
    let cents = |key: &str| values[key].as_str().map(|text| text.parse().expect("cents"));
    (
        values["minutes"].as_i64(),
        [
            cents("time_cents"),
            cents("expense_cents"),
            cents("invoiced_cents"),
            cents("received_cents"),
            cents("open_cents"),
        ],
    )
}

fn all(minutes: i64, values: [i64; 5]) -> (Option<i64>, [Option<i64>; 5]) {
    (Some(minutes), values.map(Some))
}

#[laravel::test]
async fn each_case_shows_its_hand_worked_position(app: Application) -> laravel::Result<()> {
    let books = books().await?;
    let listing = page(&app, &books.admin, BILLING).await?["listing"].clone();

    let a = row(&listing, books.case_a);
    assert_eq!(figures(&a["figures"]), all(60, [35_000, 0, 595_000, 70_000, 525_000]));
    assert_eq!(a["terms"][0]["amount_cents"], "500000");
    assert_eq!(a["client_name"], "Empresa Alfa");
    let b = row(&listing, books.case_b);
    assert_eq!(figures(&b["figures"]), all(0, [0, 7_000, 20_000, 5_000, 15_000]));
    assert_eq!(b["terms"], json!([]));
    let c = row(&listing, books.case_c);
    assert_eq!(figures(&c["figures"]), all(0, [0, 0, 390_000, 40_000, 350_000]));
    assert_eq!(listing["restricted"]["count"], 1);
    // Restricted hours are never shown or summed: beside the amount they would give the rate.
    let restricted = figures(&listing["restricted"]["figures"]);
    assert_eq!(restricted, (None, [70_000, 0, 80_000, 0, 80_000].map(Some)));
    assert_eq!(figures(&listing["unassigned"]), all(0, [0, 0, 50_000, 0, 50_000]));
    assert_eq!(
        figures(&listing["totals"]),
        all(60, [105_000, 7_000, 1_135_000, 115_000, 1_020_000])
    );
    assert_eq!(listing["fixed_fees_cents"], "500000");
    // What there is to bill comes first.
    assert_eq!(listing["rows"][0]["case_id"], books.case_a);
    assert_eq!(listing["rows"][1]["case_id"], books.case_b);
    Ok(())
}

#[laravel::test]
async fn totals_equal_the_screens_they_link_to(app: Application) -> laravel::Result<()> {
    let books = books().await?;
    let totals = page(&app, &books.admin, BILLING).await?["listing"]["totals"].clone();

    let titles = page(&app, &books.admin, "/erp/financeiro/titulos?kind=receber").await?;
    assert_eq!(totals["open_cents"], titles["totals"]["open_cents"]);

    let invoicing = page(&app, &books.admin, "/erp/financeiro/faturamento").await?;
    let sum = |keys: [&str; 2]| {
        keys.iter()
            .flat_map(|key| invoicing[*key].as_array().expect("queue").clone())
            .map(|row| {
                row["amount_cents"]
                    .as_str()
                    .expect("cents")
                    .parse::<i64>()
                    .expect("cents")
            })
            .sum::<i64>()
            .to_string()
    };
    assert_eq!(totals["time_cents"], sum(["queue", "restricted"]));
    assert_eq!(totals["expense_cents"], sum(["expense_queue", "restricted_expenses"]));
    Ok(())
}

#[laravel::test]
async fn filters_narrow_the_list_without_placing_restricted_amounts(app: Application) -> laravel::Result<()> {
    let books = books().await?;

    let client = format!("{BILLING}?client_id={}", books.client);
    let listing = page(&app, &books.admin, &client).await?["listing"].clone();
    assert_eq!(listing["case_count"], 3);
    assert_eq!(listing["restricted"], Value::Null);
    assert_eq!(listing["unassigned"]["open_cents"], "50000");
    assert_eq!(listing["totals"]["open_cents"], "940000");

    let secret = format!("{BILLING}?client_id={}", books.secret_client);
    let listing = page(&app, &books.admin, &secret).await?["listing"].clone();
    assert_eq!(listing["case_count"], 0);
    assert_eq!(listing["restricted"], Value::Null);
    assert_eq!(listing["totals"]["invoiced_cents"], "0");

    let listing = page(&app, &books.admin, &format!("{BILLING}?q=joao")).await?["listing"].clone();
    assert_eq!(listing["case_count"], 1);
    assert_eq!(listing["restricted"], Value::Null);
    assert_eq!(listing["unassigned"], Value::Null);

    // Restricted work cannot be told apart case by case, so the filter leaves all of it out of every total.
    let listing = page(&app, &books.admin, &format!("{BILLING}?pending=true")).await?["listing"].clone();
    assert_eq!(listing["case_count"], 2);
    assert_eq!(listing["restricted"], Value::Null);
    assert_eq!(listing["unassigned"], Value::Null);
    assert_eq!(listing["totals"]["time_cents"], "35000");
    assert_eq!(listing["totals"]["invoiced_cents"], "615000");
    assert_eq!(listing["totals"]["open_cents"], "540000");
    Ok(())
}

#[laravel::test]
async fn long_lists_are_cut_into_pages_with_whole_totals(app: Application) -> laravel::Result<()> {
    let books = books().await?;
    for number in 0..50 {
        case_of(
            &books.firm,
            &books.admin,
            books.client,
            &format!("Processo {number:02}"),
        )
        .await?;
    }
    let first = page(&app, &books.admin, BILLING).await?["listing"].clone();
    let last = first["last_page"].as_i64().expect("pages");
    assert!(last >= 2);
    assert_eq!(first["rows"].as_array().map(Vec::len), Some(50));
    let second = page(&app, &books.admin, &format!("{BILLING}?page={last}")).await?["listing"].clone();
    assert_eq!(second["page"], last);
    assert_eq!(second["totals"], first["totals"]);
    Ok(())
}
