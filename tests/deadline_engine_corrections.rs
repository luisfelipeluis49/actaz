//! Deadline engine corrections from the #81 legal review (#98), one test group per item. Every expected date was
//! derived by hand from a printed calendar, never by running the engine; the counting is in each test's comment.
//! Statutory text and the rule-version history: docs/domain/deadlines.md.

use app::support::deadlines::{
    CourtRef, DeadlineKind, DeadlineRequest, LengthUnit, NationalCalendar, RULE_VERSION, TriggerKind, calculate,
};
use laravel::time::civil::Date;

fn d(s: &str) -> Date {
    s.parse().expect("valid test date")
}

fn court(code: &str) -> CourtRef {
    CourtRef::parse(code).expect("valid court reference")
}

fn procedural(trigger_kind: TriggerKind, trigger: &str, length: u32, court_code: &str) -> DeadlineRequest {
    DeadlineRequest {
        kind: DeadlineKind::Procedural,
        trigger_kind,
        trigger_date: d(trigger),
        length,
        unit: LengthUnit::BusinessDays,
        doubled_reason: None,
        court: court(court_code),
        soft_offset_days: 2,
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Item 1: Lei 5.010/1966 Art. 62 "inclusive nos Tribunais Superiores".
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn art_62_applies_to_the_higher_courts_but_not_to_the_stf_or_regional_courts() {
    // Carnaval 2026: Easter Sun 05/04/2026 − 48 = Mon 16/02, − 47 = Tue 17/02 (Art. 62, III).
    // Published Thu 12/02/2026, 5 business days.
    //   Art. 62 applies: Fri 13 (1), Mon 16 and Tue 17 skipped, Wed 18 (2), Thu 19 (3), Fri 20 (4), Mon 23/02 (5).
    //   Art. 62 does not apply: Fri 13 (1), Mon 16 (2), Tue 17 (3), Wed 18 (4), Thu 19/02 (5).
    for (code, fatal, name) in [
        ("5.00", "2026-02-23", "TST"),
        ("3.00", "2026-02-23", "STJ"),
        ("6.00", "2026-02-23", "TSE"),
        ("7.00", "2026-02-23", "STM"),
        ("4.03", "2026-02-23", "TRF3 (unchanged)"),
        ("1.00", "2026-02-19", "STF stays on its own calendar (spike 0092)"),
        ("5.02", "2026-02-19", "TRT2 is not a Tribunal Superior"),
        ("8.26", "2026-02-19", "TJSP without a local calendar"),
    ] {
        let result = calculate(
            &procedural(TriggerKind::Publication, "2026-02-12", 5, code),
            &NationalCalendar,
        )
        .unwrap();
        assert_eq!(result.fatal_date, d(fatal), "{name}: {:#?}", result.trail);
        assert_eq!(result.rule_version, RULE_VERSION);
    }

    let tst = calculate(
        &procedural(TriggerKind::Publication, "2026-02-12", 5, "5.00"),
        &NationalCalendar,
    )
    .unwrap();
    assert!(!tst.has_warning("movable_court_holidays_not_applied"));
    let carnaval = tst.trail.iter().find(|s| s.date == d("2026-02-16")).unwrap();
    assert!(carnaval.legal_basis.as_deref().unwrap().contains("Art. 62, III"));
    assert!(carnaval.description.contains("Tribunais Superiores"));

    let trt = calculate(
        &procedural(TriggerKind::Publication, "2026-02-12", 5, "5.02"),
        &NationalCalendar,
    )
    .unwrap();
    assert!(trt.has_warning("movable_court_holidays_not_applied"));
}

#[test]
fn art_62_court_predicate() {
    for code in ["4.03", "3.00", "5.00", "6.00", "7.00"] {
        assert!(court(code).observes_federal_justice_holidays(), "{code}");
    }
    for code in ["1.00", "5.02", "6.26", "7.01", "8.26", "9.13"] {
        assert!(!court(code).observes_federal_justice_holidays(), "{code}");
    }
    assert!(!CourtRef::unknown().observes_federal_justice_holidays());
    assert!(court("5.00").is_higher_court());
    assert!(!court("4.03").is_higher_court());
}
