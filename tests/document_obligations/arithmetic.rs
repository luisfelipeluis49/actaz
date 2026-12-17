use super::{DEFAULT_LEADS, date};
use app::models::document_obligation::{RECURRENCE_MONTHLY, RECURRENCE_YEARLY};
use app::services::document_obligations::{
    add_months_clamped, alert_slot, days_between, occurrence_due_on, parse_lead_days,
};
use app::services::export_guard::csv_cell;

// --- Pure arithmetic ------------------------------------------------------------------------------------------------

#[test]
fn monthly_recurrence_clamps_to_month_end_and_never_drifts() {
    // 31 Jan 2028 + 1 month = 29 Feb 2028 (leap year); the series is anchored on 31 Jan, so the third occurrence is
    // 31 Mar, not 29 Mar.
    assert_eq!(add_months_clamped(date("2028-01-31"), 1), date("2028-02-29"));
    assert_eq!(add_months_clamped(date("2028-01-31"), 2), date("2028-03-31"));
    assert_eq!(add_months_clamped(date("2027-01-31"), 1), date("2027-02-28"));
    assert_eq!(add_months_clamped(date("2027-11-30"), 3), date("2028-02-29"));

    let start = date("2028-01-31");
    assert_eq!(
        occurrence_due_on(start, RECURRENCE_MONTHLY, None, 1, None),
        Some(date("2028-02-29"))
    );
    assert_eq!(
        occurrence_due_on(start, RECURRENCE_MONTHLY, None, 2, None),
        Some(date("2028-03-31"))
    );
    assert_eq!(
        occurrence_due_on(start, RECURRENCE_MONTHLY, None, 3, None),
        Some(date("2028-04-30"))
    );
}

#[test]
fn yearly_recurrence_handles_29_february() {
    // 29 Feb 2028 + 1 year = 28 Feb 2029 (no 29th); back to 29 Feb in 2032, because it is computed from the start.
    let start = date("2028-02-29");
    assert_eq!(
        occurrence_due_on(start, RECURRENCE_YEARLY, None, 1, None),
        Some(date("2029-02-28"))
    );
    assert_eq!(
        occurrence_due_on(start, RECURRENCE_YEARLY, None, 4, None),
        Some(date("2032-02-29"))
    );
    assert_eq!(add_months_clamped(start, 12), date("2029-02-28"));
}

#[test]
fn recurrence_stops_after_its_end_and_custom_days_count_civil_days() {
    let start = date("2027-12-30");
    assert_eq!(
        occurrence_due_on(start, "custom_days", Some(10), 1, None),
        Some(date("2028-01-09"))
    );
    assert_eq!(
        occurrence_due_on(start, "custom_days", Some(10), 2, Some(date("2028-01-15"))),
        None
    );
    assert_eq!(occurrence_due_on(start, "none", None, 1, None), None);
    assert_eq!(occurrence_due_on(start, "custom_days", None, 1, None), None);
}

#[test]
fn day_counts_cross_month_year_and_leap_boundaries() {
    assert_eq!(days_between(date("2027-02-27"), date("2027-03-01")), 2);
    assert_eq!(days_between(date("2028-02-28"), date("2028-03-01")), 2);
    assert_eq!(days_between(date("2027-12-31"), date("2028-01-01")), 1);
    assert_eq!(days_between(date("2028-03-01"), date("2028-02-28")), -2);
}

#[test]
fn only_the_tightest_lead_time_applies() {
    let due = date("2027-03-10");
    assert_eq!(
        alert_slot(due, date("2027-01-01"), &DEFAULT_LEADS),
        None,
        "68 days out: no lead time covers it yet"
    );
    assert_eq!(
        alert_slot(due, date("2027-02-08"), &DEFAULT_LEADS),
        Some(30),
        "30 days out: the 30-day slot"
    );
    assert_eq!(
        alert_slot(due, date("2027-02-20"), &DEFAULT_LEADS),
        Some(30),
        "18 days out: the tightest slot still covering it"
    );
    assert_eq!(
        alert_slot(due, date("2027-02-25"), &DEFAULT_LEADS),
        Some(15),
        "13 days out: 15-day slot"
    );
    assert_eq!(alert_slot(due, date("2027-03-03"), &DEFAULT_LEADS), Some(7));
    assert_eq!(alert_slot(due, date("2027-03-09"), &DEFAULT_LEADS), Some(1));
    assert_eq!(alert_slot(due, date("2027-03-10"), &DEFAULT_LEADS), Some(0));
    // Created five days before the due date: the first (and only) alert is the 7-day one.
    assert_eq!(alert_slot(due, date("2027-03-05"), &[30, 15, 7, 1]), Some(7));
}

#[test]
fn overdue_obligations_alert_once_per_week() {
    let due = date("2027-03-10");
    assert_eq!(alert_slot(due, date("2027-03-11"), &DEFAULT_LEADS), Some(-1));
    assert_eq!(alert_slot(due, date("2027-03-17"), &DEFAULT_LEADS), Some(-1));
    assert_eq!(alert_slot(due, date("2027-03-18"), &DEFAULT_LEADS), Some(-2));
    assert_eq!(alert_slot(due, date("2027-04-14"), &DEFAULT_LEADS), Some(-5));
}

#[test]
fn lead_times_are_validated_and_stored_ascending() {
    assert_eq!(parse_lead_days("30, 15,7,1,7").expect("valid"), vec![1, 7, 15, 30]);
    assert!(parse_lead_days("0").is_err());
    assert!(parse_lead_days("91").is_err());
    assert!(parse_lead_days("abc").is_err());
    assert!(parse_lead_days("").is_err());
    assert!(parse_lead_days("1,2,3,4,5,6,7").is_err());
}

#[test]
fn csv_cells_neutralise_formulas() {
    assert!(
        csv_cell("=HYPERLINK(\"x\")").contains("'=HYPERLINK"),
        "formula cells get a leading quote"
    );
    assert_eq!(csv_cell("Renovação"), "\"Renovação\"", "every cell is quoted");
}
