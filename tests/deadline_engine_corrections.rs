//! Deadline engine corrections from the #81 legal review (#98), one test group per item. Every expected date was
//! derived by hand from a printed calendar, never by running the engine; the counting is in each test's comment.
//! Statutory text and the rule-version history: docs/domain/deadlines.md.

use app::support::deadlines::{
    CourtRef, DeadlineError, DeadlineKind, DeadlineRequest, DoubledReason, LengthUnit, NationalCalendar, RULE_VERSION,
    TriggerKind, calculate,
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

// ---------------------------------------------------------------------------------------------------------------
// Item 4: doubling warnings (Arts. 180, 183, 186, 229 CPC; Lei 10.259/2001 Art. 9º; Lei 12.153/2009 Art. 7º).
// ---------------------------------------------------------------------------------------------------------------

fn warning(result: &app::support::deadlines::Calculation, code: &str) -> String {
    result
        .warnings
        .iter()
        .find(|w| w.code == code)
        .unwrap_or_else(|| panic!("missing warning {code}: {:#?}", result.warnings))
        .message
        .clone()
}

#[test]
fn doubling_warnings_name_every_statutory_exception() {
    // Published Mon 02/03/2026, 15 → 30 business days (Art. 183 CPC), national calendar: March 3–6 (4), 9–13 (9),
    // 16–20 (14), 23–27 (19), 30–31 (21), April 1 (22), 2 (23), 3 (24), 6–10 (29), Mon 13/04/2026 (30).
    let treasury = calculate(
        &DeadlineRequest {
            doubled_reason: Some(DoubledReason::PublicTreasury),
            ..procedural(TriggerKind::Publication, "2026-03-02", 15, "8.26")
        },
        &NationalCalendar,
    )
    .unwrap();
    assert_eq!(treasury.effective_length, 30, "doubled exactly once");
    assert_eq!(treasury.fatal_date, d("2026-04-13"));

    let conditions = warning(&treasury, "doubled_deadline_conditions");
    for expected in [
        "Art. 183 §2º",
        "Art. 535 CPC",
        "Art. 910 CPC",
        "Lei 12.016/2009",
        "Lei 10.259/2001, Art. 9º",
        "Lei 12.153/2009, Art. 7º",
        "controle concentrado",
    ] {
        assert!(conditions.contains(expected), "missing {expected}: {conditions}");
    }
    let stacking = warning(&treasury, "doubling_does_not_stack");
    assert!(stacking.contains("uma única vez"));
    assert!(stacking.contains("nunca são dobrados"));

    // Art. 229: no doubling in electronic records (§2º) nor, by case law, in the Juizados Especiais.
    let co_parties = calculate(
        &DeadlineRequest {
            doubled_reason: Some(DoubledReason::CoPartiesDistinctCounsel),
            ..procedural(TriggerKind::Publication, "2026-03-06", 5, "8.26")
        },
        &NationalCalendar,
    )
    .unwrap();
    let message = warning(&co_parties, "doubled_deadline_conditions");
    assert!(message.contains("autos eletrônicos"));
    assert!(message.contains("Juizados Especiais"));
    assert!(co_parties.has_warning("doubling_does_not_stack"));

    // Without doubling, none of these warnings appear.
    let plain = calculate(
        &procedural(TriggerKind::Publication, "2026-03-06", 5, "8.26"),
        &NationalCalendar,
    )
    .unwrap();
    assert!(!plain.has_warning("doubled_deadline_conditions"));
    assert!(!plain.has_warning("doubling_does_not_stack"));
}

#[test]
fn doubling_is_never_applied_to_substantive_deadlines() {
    let request = DeadlineRequest {
        kind: DeadlineKind::Substantive,
        trigger_kind: TriggerKind::Manual,
        unit: LengthUnit::Days,
        doubled_reason: Some(DoubledReason::PublicTreasury),
        ..procedural(TriggerKind::Manual, "2026-03-02", 120, "8.26")
    };
    let error = calculate(&request, &NationalCalendar).unwrap_err();
    assert_eq!(error, DeadlineError::DoublingRequiresProcedural);
    assert!(error.to_string().contains("nunca são dobrados"));
}

// ---------------------------------------------------------------------------------------------------------------
// Item 3: substantive deadlines ending in 20/12–20/01 (Art. 220 CPC covers procedural deadlines only).
// ---------------------------------------------------------------------------------------------------------------

fn substantive_days(trigger: &str, days: u32, court_code: &str) -> DeadlineRequest {
    DeadlineRequest {
        kind: DeadlineKind::Substantive,
        trigger_kind: TriggerKind::Manual,
        trigger_date: d(trigger),
        length: days,
        unit: LengthUnit::Days,
        doubled_reason: None,
        court: court(court_code),
        soft_offset_days: 2,
    }
}

#[test]
fn substantive_recess_warning_separates_closed_courts_from_open_courts() {
    let cases = [
        // 25/11/2026 + 30: 5 days left in November, 25 in December → Fri 25/12 (Natal) → Mon 28/12/2026.
        ("2026-11-25", "2026-12-28", "substantive_ends_in_recess"),
        // 07/12/2026 + 30: 24 days left in December, 6 in January → Wed 06/01/2027 (last day of the closed period).
        ("2026-12-07", "2027-01-06", "substantive_ends_in_recess"),
        // 12/12/2026 + 30: 19 days left in December, 11 in January → Mon 11/01/2027 (courts open).
        ("2026-12-12", "2027-01-11", "substantive_ends_in_january_suspension"),
        // 21/12/2026 + 30: 10 days left in December, 20 in January → Wed 20/01/2027 (last day of Art. 220).
        ("2026-12-21", "2027-01-20", "substantive_ends_in_january_suspension"),
    ];
    for (trigger, fatal, code) in cases {
        let result = calculate(&substantive_days(trigger, 30, "8.26"), &NationalCalendar).unwrap();
        assert_eq!(result.fatal_date, d(fatal), "{trigger}: {:#?}", result.trail);
        assert!(result.has_warning(code), "{trigger}: {:#?}", result.warnings);
        let other = if code == "substantive_ends_in_recess" {
            "substantive_ends_in_january_suspension"
        } else {
            "substantive_ends_in_recess"
        };
        assert!(!result.has_warning(other), "{trigger}");
    }

    let open = calculate(&substantive_days("2026-12-12", 30, "8.26"), &NationalCalendar).unwrap();
    assert!(warning(&open, "substantive_ends_in_january_suspension").contains("dia exato"));

    // 21/01/2027 is outside both periods: 22/12/2026 + 30 → Thu 21/01/2027, no recess warning.
    let after = calculate(&substantive_days("2026-12-22", 30, "8.26"), &NationalCalendar).unwrap();
    assert_eq!(after.fatal_date, d("2027-01-21"));
    assert!(!after.has_warning("substantive_ends_in_recess"));
    assert!(!after.has_warning("substantive_ends_in_january_suspension"));
}
