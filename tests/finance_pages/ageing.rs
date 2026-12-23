//! The delinquency ranges, at both ends of each.

use super::*;
use laravel::time::ToSpan;
use serde_json::json;

#[laravel::test]
async fn each_range_holds_the_titles_at_its_limits(app: Application) -> laravel::Result<()> {
    let books = office().await?;
    let day = today()?;
    let back = |days: i64| day.checked_sub(days.days()).expect("date").to_string();
    // A power of two per title: each sum can come from one set of titles only.
    for (days, value) in [
        (1, 100),
        (30, 200),
        (31, 400),
        (60, 800),
        (61, 1_600),
        (90, 3_200),
        (91, 6_400),
    ] {
        add_title(&books, bill("receber", value, &back(days))).await?;
    }
    add_title(&books, bill("receber", 12_800, &back(0))).await?;
    let paid = add_title(&books, bill("receber", 25_600, &back(10))).await?;
    settle(&books, paid, 25_600, &back(0)).await?;
    let cancelled = add_title(&books, bill("receber", 51_200, &back(10))).await?;
    finance::cancel_title(books.firm.id, cancelled, "Lançado em duplicidade", books.admin.id).await?;

    let expected = json!({"1–30":"300","31–60":"1200","61–90":"4800",">90":"6400"});
    let overview = page(&app, &books.admin, OVERVIEW).await?;
    assert_eq!(overview["aging"], expected);
    let delinquency = page(&app, &books.admin, "/erp/financeiro/inadimplencia").await?;
    assert_eq!(delinquency["totals"], expected);
    let rows = delinquency["rows"].as_array().expect("rows");
    let ranges: Vec<&str> = rows.iter().map(|row| row["bucket"].as_str().expect("range")).collect();
    assert_eq!(ranges.len(), 7);
    assert_eq!(ranges.iter().filter(|range| **range == ">90").count(), 1);
    Ok(())
}
