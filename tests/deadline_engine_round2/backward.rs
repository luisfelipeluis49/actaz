use super::support::{procedural, tjsp, warning};
use crate::common::dates::d;
use app::support::deadlines::{
    DeadlineError, DeadlineKind, DeadlineRequest, LengthUnit, NationalCalendar, RULE_VERSION, StepKind, TriggerKind,
    calculate,
};

// ---------------------------------------------------------------------------------------------------------------
// F4: counting backwards from a hearing (Arts. 219, 220 and 224 CPC; #81 round 2).
// ---------------------------------------------------------------------------------------------------------------
fn backward(event: &str, length: u32, court_code: &str) -> DeadlineRequest {
    procedural(TriggerKind::BackwardFromEvent, event, length, court_code)
}

#[test]
fn backward_gemini_example_one() {
    // Hearing Thu 18/03/2027, 10 business days (Art. 334 §5º), TJSP. The hearing day is excluded: Wed 17 (1), Tue 16
    // (2), Mon 15 (3), Fri 12 (4), Thu 11 (5), Wed 10 (6), Tue 09 (7), Mon 08 (8), Fri 05 (9), Thu 04/03/2027 (10).
    // Same as Gemini's example.
    let result = tjsp(false).calculate(&backward("2027-03-18", 10, "8.26")).unwrap();
    assert_eq!(result.fatal_date, d("2027-03-04"), "{:#?}", result.trail);
    assert_eq!(result.start_date, d("2027-03-18"));
    assert!(result.has_warning("backward_deadline"));
    assert_eq!(result.rule_version, RULE_VERSION);

    // Internal target 2 business days before: Wed 03, Tue 02/03/2027.
    let soft = tjsp(false)
        .calculate(&DeadlineRequest {
            soft_offset_days: 2,
            ..backward("2027-03-18", 10, "8.26")
        })
        .unwrap();
    assert_eq!(soft.soft_date, d("2027-03-02"));
    assert!(!soft.has_warning("soft_deadline_clamped"));
}

#[test]
fn backward_gemini_example_two_across_the_recess() {
    // Hearing Thu 28/01/2027, City of São Paulo, 10 business days: Wed 27 (1), Tue 26 (2); Mon 25/01 (São Paulo's
    // anniversary) skipped; Fri 22 (3), Thu 21 (4); 20/01 back to 20/12 skipped (Art. 220 recess; also the TJSP court
    // recess); Sat 19 and Sun 20 not business days; Fri 18/12 (5), Thu 17 (6), Wed 16 (7), Tue 15 (8), Mon 14 (9),
    // Fri 11/12/2026 (10). Same as Gemini's example.
    let result = tjsp(true).calculate(&backward("2027-01-28", 10, "8.26/1")).unwrap();
    assert_eq!(result.fatal_date, d("2026-12-11"), "{:#?}", result.trail);
    assert!(
        result
            .trail
            .iter()
            .any(|s| s.kind == StepKind::Suspended && s.legal_basis.as_deref() == Some("Art. 220 CPC"))
    );

    // Outside the capital (no 25/01 holiday): 27 (1), 26 (2), 25 (3), 22 (4), 21 (5), 18/12 (6), 17 (7), 16 (8), 15 (9),
    // Mon 14/12/2026 (10). A missing holiday makes a backward date LATER.
    let statewide = tjsp(false).calculate(&backward("2027-01-28", 10, "8.26")).unwrap();
    assert_eq!(statewide.fatal_date, d("2026-12-14"));
}

#[test]
fn backward_never_lands_on_a_reduced_hours_day() {
    // Hearing Mon 15/02/2027, 3 business days (Art. 455 §1º), TJSP: Fri 12 (1), Thu 11 (2), Wed 10/02 (3) — reduced
    // hours. Never later: back to the previous full business day; Tue 09 and Mon 08 (Carnaval) have no business →
    // Fri 05/02/2027.
    let result = tjsp(false).calculate(&backward("2027-02-15", 3, "8.26")).unwrap();
    assert_eq!(result.fatal_date, d("2027-02-05"), "{:#?}", result.trail);
    let message = warning(&result, "backward_boundary_moved_earlier");
    assert!(message.contains("10/02/2027") && message.contains("05/02/2027"));
}

#[test]
fn backward_without_a_court_calendar_warns_that_the_date_may_be_later() {
    // Hearing Thu 18/03/2027, 20 business days (Art. 477 caput), national calendar: March 17–15 (3), 12–08 (8),
    // 05–01 (13), Feb 26–22 (18), Fri 19 (19), Thu 18/02/2027 (20).
    let result = calculate(&backward("2027-03-18", 20, "8.26"), &NationalCalendar).unwrap();
    assert_eq!(result.fatal_date, d("2027-02-18"));
    assert!(warning(&result, "court_calendar_missing").contains("MAIS TARDE"));
}

#[test]
fn backward_rejects_doubling_and_substantive_kinds() {
    let doubled = DeadlineRequest {
        doubled_reason: Some(app::support::deadlines::DoubledReason::PublicTreasury),
        ..backward("2027-03-18", 10, "8.26")
    };
    assert_eq!(
        calculate(&doubled, &NationalCalendar),
        Err(DeadlineError::InvalidBackwardDeadline)
    );
    let substantive = DeadlineRequest {
        kind: DeadlineKind::Substantive,
        unit: LengthUnit::Days,
        ..backward("2027-03-18", 10, "8.26")
    };
    assert_eq!(
        calculate(&substantive, &NationalCalendar),
        Err(DeadlineError::InvalidBackwardDeadline)
    );
}

#[test]
fn backward_calendar_window_reaches_before_the_event() {
    let request = backward("2027-01-28", 10, "8.26");
    assert!(request.calendar_from() <= d("2026-12-11"));
    assert_eq!(
        procedural(TriggerKind::Publication, "2027-01-28", 10, "8.26").calendar_from(),
        d("2027-01-28")
    );
}
