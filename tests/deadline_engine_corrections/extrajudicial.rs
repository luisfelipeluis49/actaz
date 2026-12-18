use super::support::{entry, substantive_days, warning};
use crate::common::dates::d;
use app::support::deadlines::{
    CalendarEntryType, CourtCalendar, DeadlineRequest, LengthUnit, LocalCalendarEntry, NationalCalendar,
    SubstantiveNature, calculate,
};

// ---------------------------------------------------------------------------------------------------------------
// Item 2: judicial vs extrajudicial substantive deadlines (Código Civil Art. 132 §1º; Art. 975 §1º CPC).
// ---------------------------------------------------------------------------------------------------------------
fn nature(request: DeadlineRequest, nature: SubstantiveNature) -> DeadlineRequest {
    DeadlineRequest {
        substantive_nature: Some(nature),
        ..request
    }
}

fn assert_court_only_july_day_is_not_extended() {
    use SubstantiveNature::{Extrajudicial, Judicial};

    // 12/07/2026 + 30 days: 19 days left in July, 11 in August → Tue 11/08/2026, an Art. 62 IV day at the TRF3
    // (court only, not a civil holiday).
    //   Extrajudicial: not extended → Tue 11/08/2026.
    //   Judicial: extended → Wed 12/08/2026.
    let extrajudicial = calculate(
        &nature(substantive_days("2026-07-12", 30, "4.03"), Extrajudicial),
        &NationalCalendar,
    )
    .unwrap();
    assert_eq!(extrajudicial.fatal_date, d("2026-08-11"));
    assert!(warning(&extrajudicial, "extrajudicial_court_day_not_extended").contains("11/08/2026"));
    assert!(!extrajudicial.has_warning("judicial_substantive_extension"));

    let judicial = calculate(
        &nature(substantive_days("2026-07-12", 30, "4.03"), Judicial),
        &NationalCalendar,
    )
    .unwrap();
    assert_eq!(judicial.fatal_date, d("2026-08-12"));
    assert!(warning(&judicial, "judicial_substantive_extension").contains("Art. 975, §1º"));

    // Unset nature = judicial (every substantive deadline stored before this rule): same date as above.
    let legacy = calculate(&substantive_days("2026-07-12", 30, "4.03"), &NationalCalendar).unwrap();
    assert_eq!(legacy.fatal_date, d("2026-08-12"));
}

fn assert_christmas_recess_split() {
    use SubstantiveNature::{Extrajudicial, Judicial};

    // 25/11/2026 + 30 → Fri 25/12/2026 (Natal, civil holiday) at the TRF3.
    //   Extrajudicial: Sat 26 and Sun 27 skipped; Mon 28/12 is an Art. 62 I day (court only) → Mon 28/12/2026.
    //   Judicial: 26, 27 weekend; 28/12–06/01 Art. 62 I (01/01 is also national) → Thu 07/01/2027.
    let extrajudicial = calculate(
        &nature(substantive_days("2026-11-25", 30, "4.03"), Extrajudicial),
        &NationalCalendar,
    )
    .unwrap();
    assert_eq!(extrajudicial.fatal_date, d("2026-12-28"));
    assert!(extrajudicial.has_warning("substantive_extension_review"));
    assert!(warning(&extrajudicial, "substantive_ends_in_recess").contains("Prazo extrajudicial"));
    let judicial = calculate(
        &nature(substantive_days("2026-11-25", 30, "4.03"), Judicial),
        &NationalCalendar,
    )
    .unwrap();
    assert_eq!(judicial.fatal_date, d("2027-01-07"));
    // Extended into January: the "ends on the exact day" warning would contradict the extension, so it is not shown.
    assert!(!judicial.has_warning("substantive_ends_in_january_suspension"));
    assert!(judicial.has_warning("judicial_substantive_extension"));
}

fn assert_tjsp_court_closures() {
    use SubstantiveNature::{Extrajudicial, Judicial};

    // TJSP 2026 court calendar: Thu 09/07 Data Magna (holiday entry) and Fri 10/07 no court business.
    // 10/06/2026 + 30: 20 days left in June, 10 in July → Fri 10/07/2026.
    //   Extrajudicial: no court business is court only → Fri 10/07/2026, with a warning.
    //   Judicial: Sat 11, Sun 12 → Mon 13/07/2026.
    let tjsp = CourtCalendar::new(
        vec![
            entry(
                "data-magna",
                CalendarEntryType::Holiday,
                "2026-07-09",
                "2026-07-09",
                "Data Magna",
            ),
            entry(
                "ponte",
                CalendarEntryType::NoCourtBusiness,
                "2026-07-10",
                "2026-07-10",
                "Suspensão do expediente",
            ),
        ],
        [2026],
    );
    let extrajudicial = tjsp
        .calculate(&nature(substantive_days("2026-06-10", 30, "8.26"), Extrajudicial))
        .unwrap();
    assert_eq!(extrajudicial.fatal_date, d("2026-07-10"));
    assert!(extrajudicial.has_warning("extrajudicial_court_day_not_extended"));
    let judicial = tjsp
        .calculate(&nature(substantive_days("2026-06-10", 30, "8.26"), Judicial))
        .unwrap();
    assert_eq!(judicial.fatal_date, d("2026-07-13"));

    assert_data_magna_may_be_a_state_civil_holiday(&tjsp);
}

fn assert_data_magna_may_be_a_state_civil_holiday(tjsp: &CourtCalendar) {
    use SubstantiveNature::Extrajudicial;

    // A court-calendar holiday may also be a state civil holiday (Data Magna, 09/07); the engine cannot tell, so the
    // extrajudicial date stays on the earlier day and the warning says to check. 09/06/2026 + 30 → Thu 09/07/2026.
    let data_magna = tjsp
        .calculate(&nature(substantive_days("2026-06-09", 30, "8.26"), Extrajudicial))
        .unwrap();
    assert_eq!(data_magna.fatal_date, d("2026-07-09"));
    assert!(warning(&data_magna, "extrajudicial_court_day_not_extended").contains("feriado civil estadual"));
}

fn assert_weekends_and_national_holidays_still_extend() {
    use SubstantiveNature::Extrajudicial;

    // Weekends and national holidays still extend an extrajudicial deadline: 29/02/2024 + 1 year → Sat 01/03/2025
    // → Mon 03/03/2025 (Carnaval Mon 03/03/2025 is not a national holiday).
    let weekend = calculate(
        &DeadlineRequest {
            unit: LengthUnit::Years,
            length: 1,
            ..nature(substantive_days("2024-02-29", 1, "8.26"), Extrajudicial)
        },
        &NationalCalendar,
    )
    .unwrap();
    assert_eq!(weekend.fatal_date, d("2025-03-03"));
}

#[test]
fn extrajudicial_deadlines_are_not_extended_by_court_only_days() {
    assert_court_only_july_day_is_not_extended();
    assert_christmas_recess_split();
    assert_tjsp_court_closures();
    assert_weekends_and_national_holidays_still_extend();
}

fn civil_holiday_entry(key: &str, on: &str, title: &str) -> LocalCalendarEntry {
    LocalCalendarEntry {
        civil_holiday: true,
        ..entry(key, CalendarEntryType::Holiday, on, on, title)
    }
}

fn assert_civil_holiday_extends_extrajudicial_deadline() {
    use SubstantiveNature::Extrajudicial;

    // 09/06/2026 + 30 → Thu 09/07/2026, Data Magna (Lei estadual SP 9.497/1997), marked civil: extended. Fri 10/07 is
    // a court-only closure, which does not extend an extrajudicial deadline → Fri 10/07/2026.
    let tjsp = CourtCalendar::new(
        vec![
            civil_holiday_entry("data-magna", "2026-07-09", "Data Magna"),
            entry(
                "ponte",
                CalendarEntryType::NoCourtBusiness,
                "2026-07-10",
                "2026-07-10",
                "Suspensão do expediente",
            ),
        ],
        [2026],
    );
    let result = tjsp
        .calculate(&nature(substantive_days("2026-06-09", 30, "8.26"), Extrajudicial))
        .unwrap();
    assert_eq!(result.fatal_date, d("2026-07-10"), "{:#?}", result.trail);
}

fn assert_civil_entry_beats_court_only_entry_on_the_same_day() {
    use SubstantiveNature::Extrajudicial;

    // A court-wide holiday and a civil holiday of the unit on the same day (Corpus Christi, Thu 04/06/2026): the civil
    // one wins. 05/05/2026 + 30 → Thu 04/06/2026 → Fri 05/06/2026.
    let both = CourtCalendar::new(
        vec![
            entry(
                "corpus-tribunal",
                CalendarEntryType::Holiday,
                "2026-06-04",
                "2026-06-04",
                "Corpus Christi",
            ),
            civil_holiday_entry("corpus-sp", "2026-06-04", "Corpus Christi (São Paulo)"),
        ],
        [2026],
    );
    let result = both
        .calculate(&nature(substantive_days("2026-05-05", 30, "8.26"), Extrajudicial))
        .unwrap();
    assert_eq!(result.fatal_date, d("2026-06-05"), "{:#?}", result.trail);
    assert!(!result.has_warning("extrajudicial_court_day_not_extended"));

    assert_court_only_corpus_christi_keeps_the_warning();
}

fn assert_court_only_corpus_christi_keeps_the_warning() {
    use SubstantiveNature::Extrajudicial;

    // Without the civil entry the same deadline stays on Thu 04/06/2026 (court-only), with the warning.
    let court_only = CourtCalendar::new(
        vec![entry(
            "corpus-tribunal",
            CalendarEntryType::Holiday,
            "2026-06-04",
            "2026-06-04",
            "Corpus Christi",
        )],
        [2026],
    );
    let result = court_only
        .calculate(&nature(substantive_days("2026-05-05", 30, "8.26"), Extrajudicial))
        .unwrap();
    assert_eq!(result.fatal_date, d("2026-06-04"));
    assert!(result.has_warning("extrajudicial_court_day_not_extended"));
}

/// Owner decision 2026-12-03: a court-calendar holiday marked as a civil holiday (state or municipal law) extends an
/// extrajudicial substantive deadline (Código Civil Art. 132 §1º); a court-only one still never does.
#[test]
fn a_civil_holiday_entry_extends_an_extrajudicial_deadline() {
    assert_civil_holiday_extends_extrajudicial_deadline();
    assert_civil_entry_beats_court_only_entry_on_the_same_day();
}
