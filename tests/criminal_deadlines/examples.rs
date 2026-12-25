//! The examples of the review of #519, counted by hand from the law and compared with the page, on the real calendar of
//! the TJSP (`docs/domain/court-calendar.md`). A date that is later than the one here can lose a case.

use super::*;

struct Example {
    trigger: (&'static str, &'static str),
    days: &'static str,
    /// More fields of the form, as in a query.
    more: &'static str,
    /// The calendar of one comarca, by its code in the seeds.
    comarca: Option<&'static str>,
    fatal: &'static str,
    count: &'static str,
}

const fn example(
    trigger: (&'static str, &'static str),
    days: &'static str,
    more: &'static str,
    fatal: &'static str,
    count: &'static str,
) -> Example {
    Example {
        trigger,
        days,
        more,
        comarca: None,
        fatal,
        count,
    }
}

const fn in_comarca(comarca: &'static str, example: Example) -> Example {
    Example {
        comarca: Some(comarca),
        ..example
    }
}

const SAO_PAULO: &str = "7066";
const SANTOS: &str = "tjsp-santos";
const CUSTODY: &str = "recess_rule=custody";
const NO_EXCEPTION: &str = "recess_rule=suspended";
const DEFENDER_NO_EXCEPTION: &str = "recess_rule=suspended&doubled_reason=public_defender";
const DEFENDER_CUSTODY: &str = "recess_rule=custody&doubled_reason=public_defender";
const PORTAL_READ: &str = "alternate_trigger_kind=intimation&alternate_trigger_date=2027-02-26";

/// CPP art. 798: calendar days, the first one out, the last one moved to a working day.
const PLAIN: [Example; 11] = [
    example(("publication", "2027-03-01"), "10", "", "2027-03-11", "02 to 11/03"),
    // A citation by the officer of the court counts from its own day (art. 798 §5º, a; Súmula 710 STF).
    example(("manual", "2027-03-01"), "10", "", "2027-03-11", "02 to 11/03"),
    example(
        ("availability", "2027-03-05"),
        "5",
        "",
        "2027-03-15",
        "out Mon 08; 09 to Sat 13; Mon 15/03",
    ),
    example(
        ("intimation", "2027-03-05"),
        "5",
        "",
        "2027-03-12",
        "read on a Friday: Mon 08 to Fri 12/03",
    ),
    // The tenth day of the portal is Sat 13/03: the notice is that day (Lei 11.419 art. 5º §3º), the count starts Mon 15.
    example(
        ("tacit_electronic", "2027-03-03"),
        "5",
        "",
        "2027-03-19",
        "Mon 15 to Fri 19/03",
    ),
    example(
        ("publication", "2027-09-06"),
        "5",
        "",
        "2027-09-13",
        "07/09 can't start; 08 to Sun 12; Mon 13/09",
    ),
    example(
        ("publication", "2027-07-05"),
        "4",
        "",
        "2027-07-12",
        "06 to Fri 09/07, holiday of the state; Mon 12/07",
    ),
    in_comarca(
        SAO_PAULO,
        example(
            ("publication", "2027-01-22"),
            "3",
            "",
            "2027-01-28",
            "25/01 is a city holiday; 26 to 28/01",
        ),
    ),
    example(
        ("publication", "2027-02-24"),
        "5",
        "",
        "2027-03-01",
        "25 to 28/02 and 01/03",
    ),
    example(
        ("publication", "2028-02-21"),
        "10",
        "",
        "2028-03-02",
        "leap year: 22 to 29/02 (8), 01 and 02/03",
    ),
    // The gazette alone: out Tue 02/03, 03 to Sun 07/03, Mon 08/03. The portal, read on Fri 26/02, is earlier.
    example(
        ("availability", "2027-03-01"),
        "5",
        PORTAL_READ,
        "2027-03-05",
        "Mon 01 to Fri 05/03",
    ),
];

/// CPP art. 798-A: no day counts from 20/12 to 20/01, unless an exception applies.
const YEAR_END: [Example; 7] = [
    example(
        ("publication", "2026-12-29"),
        "5",
        CUSTODY,
        "2027-01-04",
        "30/12 to Sun 03/01; Mon 04/01",
    ),
    example(
        ("availability", "2026-12-18"),
        "5",
        NO_EXCEPTION,
        "2027-01-25",
        "21 to Mon 25/01",
    ),
    example(
        ("publication", "2026-12-18"),
        "5",
        CUSTODY,
        "2026-12-28",
        "21 to Fri 25/12, Christmas; Mon 28/12",
    ),
    example(
        ("publication", "2026-12-14"),
        "5",
        DEFENDER_NO_EXCEPTION,
        "2027-01-25",
        "ten days: 15 to 19/12 (5), 21 to 25/01 (10)",
    ),
    example(
        ("publication", "2026-12-14"),
        "5",
        DEFENDER_CUSTODY,
        "2026-12-24",
        "ten days: 15 to 24/12",
    ),
    // On appeal, the seat of the tribunal: 26/01 is a holiday only in Santos (`courts.rs` moves a case there).
    example(("publication", "2027-01-21"), "5", "", "2027-01-26", "22 to Tue 26/01"),
    in_comarca(
        SANTOS,
        example(
            ("publication", "2027-01-21"),
            "5",
            "",
            "2027-01-27",
            "the same days, first instance; Wed 27/01",
        ),
    ),
];

async fn assert_example(app: &Application, w: &World, example: &Example) -> laravel::Result<()> {
    let mut query = format!(
        "legal_case_id={}&kind=criminal&unit=days&trigger_kind={}&trigger_date={}&length={}&{}",
        w.criminal.id, example.trigger.0, example.trigger.1, example.days, example.more
    );
    if let Some(comarca) = example.comarca {
        query.push_str(&format!("&court_ref={}", unit_code(comarca).await?));
    }
    let response = app
        .get(format!("/erp/juridico/prazos/calculo?{query}"))
        .acting_as(&w.admin)
        .await;
    response.assert_ok();
    let shown: Value = response.json();
    assert_eq!(
        shown["calculation"]["fatal_date"], example.fatal,
        "{} [{query}] {shown:#}",
        example.count
    );
    Ok(())
}

#[laravel::test]
async fn the_dates_counted_by_hand(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    for example in PLAIN.iter().chain(&YEAR_END) {
        assert_example(&app, &w, example).await?;
    }
    Ok(())
}

/// Published Mon 14/12/2026, five days: 15 to Sat 19/12. The next working day, Mon 21/12, is already in the suspension
/// and in the recess of the TJSP. The law does not say whether that moves the end to January, so the date stays early
/// and the person is told.
#[laravel::test]
async fn an_end_on_the_last_saturday_keeps_the_earlier_date(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let form = and(facts(&w.criminal, "2026-12-14", CRIMINAL), "length", "5");
    let shown = preview(&app, &w.admin, &and(form, "recess_rule", "suspended")).await;
    assert_eq!(shown["fatal_date"], "2026-12-21");
    assert!(warns(&shown, "criminal_end_meets_suspension"));
    Ok(())
}

#[laravel::test]
async fn the_page_says_what_to_confirm(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let form = facts(&w.criminal, "2027-03-01", CRIMINAL);
    let plain = preview(&app, &w.admin, &form).await;
    let manual = preview(&app, &w.admin, &and(form.clone(), "trigger_kind", "manual")).await;
    let doubled = preview(&app, &w.admin, &and(form, "doubled_reason", "public_defender")).await;
    for (code, shown) in [
        ("criminal_manual_trigger", &manual),
        ("criminal_defender_doubling", &doubled),
    ] {
        assert!(warns(shown, code), "{code}");
        assert!(!warns(&plain, code), "{code}");
    }
    Ok(())
}
