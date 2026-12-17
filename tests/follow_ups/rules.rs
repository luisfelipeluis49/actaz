use super::*;

// ---------------------------------------------------------------------------------------------------------------
// The date helper (pure).

/// Rule 7's own example: request 08/03/2027 (Monday) → 10/03 (Wednesday), 15/03 (Monday), 23/03/2027 (Tuesday).
#[test]
fn rule_7_example_without_weekends() {
    assert_eq!(d("2027-03-08").weekday(), Weekday::Monday);
    let dates = follow_up_dates(d("2027-03-08"));
    assert_eq!(dates, [d("2027-03-10"), d("2027-03-15"), d("2027-03-23")]);
    assert_eq!(
        dates.map(|date| date.weekday()),
        [Weekday::Wednesday, Weekday::Monday, Weekday::Tuesday]
    );
}

/// Rule 7: "Sends that fall on a weekend go out the next business day (request 12/03/2027 → 15/03, 19/03)". D+2 is
/// Sunday 14/03 → Monday 15/03; D+7 is Friday 19/03; D+15 is Saturday 27/03 → Monday 29/03/2027. Good Friday
/// (26/03/2027) is not on the way and is not a national holiday anyway.
#[test]
fn rule_7_example_with_weekends() {
    assert_eq!(d("2027-03-12").weekday(), Weekday::Friday);
    assert_eq!(d("2027-03-14").weekday(), Weekday::Sunday);
    assert_eq!(d("2027-03-27").weekday(), Weekday::Saturday);
    assert_eq!(
        follow_up_dates(d("2027-03-12")),
        [d("2027-03-15"), d("2027-03-19"), d("2027-03-29")]
    );
}

/// Owner decision on #36: national holidays move a reminder too. 21/04/2027 is a Wednesday and Tiradentes (Lei
/// 662/1949, art. 1º), so a request on Monday 19/04 gets 22/04 (Thursday), 26/04 (Monday) and 04/05/2027 (Tuesday).
#[test]
fn national_holiday_moves_the_reminder() {
    let tiradentes = d("2027-04-21");
    assert_eq!(tiradentes.weekday(), Weekday::Wednesday);
    let reason = NationalCalendar
        .non_working_reason(&CourtRef::unknown(), tiradentes)
        .expect("Tiradentes is in the calendar data");
    assert_eq!(reason.kind, NonWorkingKind::Holiday);
    assert!(reason.description.contains("Tiradentes"));
    assert!(!is_business_day(tiradentes));

    assert_eq!(
        follow_up_dates(d("2027-04-19")),
        [d("2027-04-22"), d("2027-04-26"), d("2027-05-04")]
    );
    assert_eq!(d("2027-05-04").weekday(), Weekday::Tuesday);
}

/// New Year's Day (Lei 662/1949, art. 1º) is Friday 01/01/2027, so D+2 from 30/12/2026 runs to Monday 04/01. D+7 is
/// 06/01/2027: inside the Lei 5.010/1966 art. 62 days and the CPC art. 220 recess, which bind courts only, so it stays.
#[test]
fn new_year_moves_but_court_recess_does_not() {
    assert_eq!(d("2027-01-01").weekday(), Weekday::Friday);
    assert_eq!(
        follow_up_dates(d("2026-12-30")),
        [d("2027-01-04"), d("2027-01-06"), d("2027-01-14")]
    );
}

/// Court calendars and religious days that are not national holidays don't count: Carnaval Monday (08/02/2027) and
/// Good Friday (26/03/2027) stay. 06/02/2027 is a Saturday: D+7 (13/02) and D+15 (21/02) fall on a weekend.
#[test]
fn court_and_religious_days_are_ignored() {
    assert_eq!(d("2027-02-06").weekday(), Weekday::Saturday);
    assert_eq!(
        follow_up_dates(d("2027-02-06")),
        [d("2027-02-08"), d("2027-02-15"), d("2027-02-22")]
    );
    assert_eq!(d("2027-03-24").weekday(), Weekday::Wednesday);
    assert_eq!(d("2027-03-26").weekday(), Weekday::Friday);
    assert_eq!(
        follow_up_dates(d("2027-03-24")),
        [d("2027-03-26"), d("2027-03-31"), d("2027-04-08")]
    );
}
