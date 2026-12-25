use super::support::{Case, assert_cases, procedural};
use crate::common::dates::d;
use app::support::deadlines::{
    CourtRef, DeadlineError, DeadlineKind, DeadlineRequest, DoubledReason, FixtureCalendar, LengthUnit,
    NationalCalendar, NonWorkingDays, NonWorkingKind, StepKind, TriggerKind, add_months, calculate, easter_sunday,
    is_in_recess,
};
use laravel::time::civil::date;

fn substantive(trigger: &str, length: u32, unit: LengthUnit) -> DeadlineRequest {
    DeadlineRequest {
        kind: DeadlineKind::Substantive,
        trigger_kind: TriggerKind::Manual,
        trigger_date: d(trigger),
        length,
        unit,
        doubled_reason: None,
        substantive_nature: None,
        court: CourtRef::unknown(),
        soft_offset_days: 2,
        alternate_trigger: None,
        recess: None,
    }
}

fn calendar_and_month_substantive_cases() -> Vec<Case> {
    vec![
        Case {
            // 10/03/2026 + 30 calendar days: start excluded → 31 − 10 = 21 days in March, 9 more → Thu 09/04/2026.
            name: "calendar days",
            basis: "Código Civil, Art. 132, caput",
            request: substantive("2026-03-10", 30, LengthUnit::Days),
            fatal: "2026-04-09",
        },
        Case {
            // 31/01/2027 + 1 month: no 31/02 → "no imediato" → Mon 01/03/2027.
            name: "month-end: 31/01 + 1 month",
            basis: "Código Civil, Art. 132, §3º",
            request: substantive("2027-01-31", 1, LengthUnit::Months),
            fatal: "2027-03-01",
        },
        Case {
            // 15/01/2027 + 1 month = Mon 15/02/2027 (same day number).
            name: "months end on the same day number",
            basis: "Código Civil, Art. 132, §3º",
            request: substantive("2027-01-15", 1, LengthUnit::Months),
            fatal: "2027-02-15",
        },
    ]
}

fn leap_year_and_holiday_substantive_cases() -> Vec<Case> {
    vec![
        Case {
            // 29/02/2024 + 1 year: no 29/02/2025 → 01/03/2025 (Sat) → §1º extension → Mon 03/03/2025.
            name: "leap day + 1 year",
            basis: "Código Civil, Art. 132, §§1º e 3º — TODO(legal) sábados",
            request: substantive("2024-02-29", 1, LengthUnit::Years),
            fatal: "2025-03-03",
        },
        Case {
            // 10/03/2026 + 2 years = Fri 10/03/2028.
            name: "years",
            basis: "Código Civil, Art. 132, §3º",
            request: substantive("2026-03-10", 2, LengthUnit::Years),
            fatal: "2028-03-10",
        },
        Case {
            // 25/11/2026 + 30 days = Fri 25/12/2026 (Natal) → Sat 26, Sun 27 → Mon 28/12/2026. No Art. 220 suspension.
            name: "end on a national holiday is extended, recess ignored",
            basis: "Código Civil, Art. 132, §1º; Art. 220 CPC só processual",
            request: substantive("2026-11-25", 30, LengthUnit::Days),
            fatal: "2026-12-28",
        },
    ]
}

#[test]
fn substantive_deadlines_follow_civil_code_article_132() {
    let mut cases = calendar_and_month_substantive_cases();
    cases.extend(leap_year_and_holiday_substantive_cases());
    assert_cases(cases, &NationalCalendar);
}

#[test]
fn add_months_uses_the_next_day_when_the_day_number_is_missing() {
    // Código Civil, Art. 132, §3º: "no imediato, se faltar exata correspondência".
    assert_eq!(add_months(d("2024-01-31"), 1).unwrap(), (d("2024-03-01"), false));
    assert_eq!(add_months(d("2024-01-29"), 1).unwrap(), (d("2024-02-29"), true));
    assert_eq!(add_months(d("2024-02-29"), 12).unwrap(), (d("2025-03-01"), false));
    assert_eq!(add_months(d("2024-02-29"), 48).unwrap(), (d("2028-02-29"), true));
    assert_eq!(add_months(d("2026-08-31"), 1).unwrap(), (d("2026-10-01"), false));
    assert_eq!(add_months(d("2026-11-30"), 2).unwrap(), (d("2027-01-30"), true));
}

#[test]
fn substantive_extension_keeps_the_unextended_date_in_a_warning() {
    // TODO(legal): Art. 132 §1º for decadência and weekends — the nominal date stays visible.
    let result = calculate(&substantive("2026-11-25", 30, LengthUnit::Days), &NationalCalendar).unwrap();

    assert!(result.has_warning("substantive_extension_review"));
    assert!(result.has_warning("substantive_ends_in_recess"));
    let warning = result
        .warnings
        .iter()
        .find(|w| w.code == "substantive_extension_review")
        .unwrap();
    assert!(warning.message.contains("25/12/2026"));
}

#[test]
fn invalid_combinations_are_rejected() {
    let calendar = NationalCalendar;

    let procedural_in_days = DeadlineRequest {
        unit: LengthUnit::Days,
        ..procedural(TriggerKind::Publication, "2026-03-02", 5)
    };
    assert_eq!(
        calculate(&procedural_in_days, &calendar),
        Err(DeadlineError::ProceduralRequiresBusinessDays)
    );

    let substantive_in_business_days = substantive("2026-03-02", 5, LengthUnit::BusinessDays);
    assert_eq!(
        calculate(&substantive_in_business_days, &calendar),
        Err(DeadlineError::SubstantiveRequiresCalendarUnit)
    );

    let doubled_substantive = DeadlineRequest {
        doubled_reason: Some(DoubledReason::PublicTreasury),
        ..substantive("2026-03-02", 5, LengthUnit::Days)
    };
    assert_eq!(
        calculate(&doubled_substantive, &calendar),
        Err(DeadlineError::DoublingRequiresProcedural)
    );

    assert_eq!(
        calculate(&procedural(TriggerKind::Publication, "2026-03-02", 0), &calendar),
        Err(DeadlineError::InvalidLength)
    );
}

#[test]
fn doubling_is_explicit_and_warns_about_its_conditions() {
    // Art. 229 §2º CPC: no doubling in electronic records — the user chose it, so the engine only warns.
    let request = DeadlineRequest {
        doubled_reason: Some(DoubledReason::CoPartiesDistinctCounsel),
        ..procedural(TriggerKind::Publication, "2026-03-06", 5)
    };
    let result = calculate(&request, &NationalCalendar).unwrap();

    assert_eq!(result.effective_length, 10);
    // Fri 06/03 → 9..13 (5), 16..20 (10) → Fri 20/03.
    assert_eq!(result.fatal_date, d("2026-03-20"));
    assert!(result.trail.iter().any(|s| s.kind == StepKind::Doubled));
    let warning = result
        .warnings
        .iter()
        .find(|w| w.code == "doubled_deadline_conditions")
        .unwrap();
    assert!(warning.message.contains("autos eletrônicos"));

    let undoubled = calculate(
        &procedural(TriggerKind::Publication, "2026-03-06", 5),
        &NationalCalendar,
    )
    .unwrap();
    assert_eq!(undoubled.effective_length, 5);
}

#[test]
fn soft_deadline_is_business_days_before_and_never_after_the_fatal_date() {
    // Fatal Tue 24/03/2026; 2 business days back → Mon 23 (1), Fri 20 (2).
    let result = calculate(
        &procedural(TriggerKind::Availability, "2026-03-02", 15),
        &NationalCalendar,
    )
    .unwrap();
    assert_eq!(result.soft_date, d("2026-03-20"));

    let zero = DeadlineRequest {
        soft_offset_days: 0,
        ..procedural(TriggerKind::Availability, "2026-03-02", 15)
    };
    assert_eq!(calculate(&zero, &NationalCalendar).unwrap().soft_date, d("2026-03-24"));

    // Fatal Mon 23/11/2026; back: Sun, Sat, Fri 20/11 holiday skipped, Thu 19 (1), Wed 18 (2) → before the start
    // day (publication Thu 19/11) → clamped to 19/11 with a warning.
    let short = calculate(
        &procedural(TriggerKind::Publication, "2026-11-19", 1),
        &NationalCalendar,
    )
    .unwrap();
    assert_eq!(short.soft_date, d("2026-11-19"));
    assert!(short.has_warning("soft_deadline_clamped"));

    // Property: for every trigger day of 2026 and any offset, soft ≤ fatal.
    let mut day = d("2026-01-01");
    while day.year() == 2026 {
        for offset in [0, 2, 5, 30] {
            let request = DeadlineRequest {
                soft_offset_days: offset,
                ..procedural(TriggerKind::Availability, &day.to_string(), 5)
            };
            let result = calculate(&request, &NationalCalendar).unwrap();
            assert!(result.soft_date <= result.fatal_date, "{day} offset {offset}");
            assert!(result.fatal_date > day);
        }
        day = day.tomorrow().unwrap();
    }
}

#[test]
fn calculation_trail_explains_each_step() {
    // Fri 04/09/2026 availability, Mon 07/09 holiday.
    let result = calculate(
        &procedural(TriggerKind::Availability, "2026-09-04", 3),
        &NationalCalendar,
    )
    .unwrap();

    let holiday = result
        .trail
        .iter()
        .find(|s| s.date == d("2026-09-07"))
        .expect("holiday in trail");
    assert_eq!(holiday.kind, StepKind::Skipped);
    assert!(holiday.description.contains("Independência"));
    assert!(holiday.legal_basis.as_deref().unwrap().contains("Lei 662/1949"));

    let publication = result.trail.iter().find(|s| s.kind == StepKind::Publication).unwrap();
    assert_eq!(publication.date, d("2026-09-08"));
    assert!(publication.legal_basis.as_deref().unwrap().contains("Art. 224 §2º"));

    let fatal = result.trail.iter().find(|s| s.kind == StepKind::Fatal).unwrap();
    assert_eq!(fatal.date, result.fatal_date);

    // Recess is a single step, not 32 lines.
    let recess = calculate(
        &procedural(TriggerKind::Availability, "2026-12-14", 15),
        &NationalCalendar,
    )
    .unwrap();
    assert_eq!(recess.trail.iter().filter(|s| s.kind == StepKind::Suspended).count(), 1);
}

#[test]
fn missing_court_calendar_warns_that_the_date_is_conservative() {
    let result = calculate(
        &procedural(TriggerKind::Publication, "2026-03-06", 5),
        &NationalCalendar,
    )
    .unwrap();
    let warning = result
        .warnings
        .iter()
        .find(|w| w.code == "court_calendar_missing")
        .unwrap();
    assert!(warning.message.contains("não configurado"));
    assert!(warning.message.contains("mais cedo"));
    assert!(warning.message.contains("Art. 220"));

    let configured = FixtureCalendar::national().with_local_calendar();
    let result = calculate(&procedural(TriggerKind::Publication, "2026-03-06", 5), &configured).unwrap();
    assert!(!result.has_warning("court_calendar_missing"));
}

#[test]
fn national_calendar_cites_the_statutes() {
    let any = CourtRef::unknown();
    let cal = NationalCalendar;

    for (day, basis) in [
        ("2026-01-01", "Lei 662/1949"),
        ("2026-04-21", "Lei 662/1949"),
        ("2026-05-01", "Lei 662/1949"),
        ("2026-09-07", "Lei 662/1949"),
        ("2026-10-12", "Lei 6.802/1980"),
        ("2026-11-02", "Lei 662/1949"),
        ("2026-11-15", "Lei 662/1949"),
        ("2026-11-20", "Lei 14.759/2023"),
        ("2026-12-25", "Lei 662/1949"),
    ] {
        let reason = cal
            .non_working_reason(&any, d(day))
            .unwrap_or_else(|| panic!("{day} is a holiday"));
        assert_eq!(reason.kind, NonWorkingKind::Holiday, "{day}");
        assert!(reason.legal_basis.contains(basis), "{day}: {}", reason.legal_basis);
    }

    // Lei 14.759/2023 was published on 22/12/2023: Mon 20/11/2023 was an ordinary business day.
    assert!(cal.non_working_reason(&any, d("2023-11-20")).is_none());
    // Good Friday and Corpus Christi are not national holidays under federal law (local calendars, #25).
    assert!(cal.non_working_reason(&any, d("2026-04-03")).is_none());
    assert!(cal.non_working_reason(&any, d("2026-06-04")).is_none());
    // 11/08 is a holiday only in the Justiça Federal (Lei 5.010/1966, Art. 62, IV).
    assert!(cal.non_working_reason(&any, d("2026-08-11")).is_none());
    assert_federal_only_holidays_are_cited();
    assert_eq!(
        cal.non_working_reason(&any, d("2026-03-07")).unwrap().kind,
        NonWorkingKind::Weekend
    );
}

fn assert_federal_only_holidays_are_cited() {
    let cal = NationalCalendar;
    let federal = CourtRef::parse("4.03").unwrap();
    assert!(
        cal.non_working_reason(&federal, d("2026-08-11"))
            .unwrap()
            .legal_basis
            .contains("Art. 62, IV")
    );
    assert!(
        cal.non_working_reason(&federal, d("2026-12-08"))
            .unwrap()
            .legal_basis
            .contains("Lei 6.741/1979")
    );
}

#[test]
fn easter_and_derived_movable_dates() {
    // Known Gregorian Easter Sundays.
    assert_eq!(easter_sunday(2024), date(2024, 3, 31));
    assert_eq!(easter_sunday(2025), date(2025, 4, 20));
    assert_eq!(easter_sunday(2026), date(2026, 4, 5));
    assert_eq!(easter_sunday(2027), date(2027, 3, 28));
    assert_eq!(easter_sunday(2028), date(2028, 4, 16));

    let federal = CourtRef::parse("4.03").unwrap();
    // Carnaval 2027: Easter 28/03 − 48 = Mon 08/02, − 47 = Tue 09/02.
    for day in ["2027-02-08", "2027-02-09"] {
        let reason = NationalCalendar.non_working_reason(&federal, d(day)).unwrap();
        assert!(reason.legal_basis.contains("Art. 62, III"), "{day}");
    }
    // Ash Wednesday is not listed in Art. 62.
    assert!(NationalCalendar.non_working_reason(&federal, d("2027-02-10")).is_none());
}

#[test]
fn recess_and_court_reference_parsing() {
    assert!(is_in_recess(d("2026-12-20")));
    assert!(is_in_recess(d("2027-01-20")));
    assert!(!is_in_recess(d("2026-12-19")));
    assert!(!is_in_recess(d("2027-01-21")));

    let tjsp = CourtRef::parse("8.26").unwrap();
    assert_eq!(tjsp.code().as_deref(), Some("8.26"));
    assert!(!tjsp.is_federal_justice());

    let from_cnj = CourtRef::parse("0001234-56.2026.4.03.6100").unwrap();
    assert_eq!(from_cnj, CourtRef::new(4, 3));
    assert!(from_cnj.is_federal_justice());

    // court_ref format agreed with #8/#25: "J.TR" with an optional "/unit_id".
    let with_unit = CourtRef::parse("8.26/0100").unwrap();
    assert_eq!(with_unit.code().as_deref(), Some("8.26/0100"));
    assert_eq!(with_unit.unit.as_deref(), Some("0100"));
    assert!(CourtRef::parse("8.26/").is_none());

    assert!(CourtRef::parse("").is_none());
    assert!(CourtRef::parse("TJSP").is_none());
    assert!(CourtRef::parse("0.26").is_none());
    assert!(CourtRef::parse("8.2").is_none());
}
