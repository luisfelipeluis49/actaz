//! Deadline engine tests (AGENTS.md rule 5). Every expected date was derived by hand from a printed calendar,
//! never by running the engine; the derivation is in each row's comment. Statutory text: docs/domain/deadlines.md.

use app::support::deadlines::{
    CourtRef, DeadlineError, DeadlineKind, DeadlineRequest, DoubledReason, FixtureCalendar, LengthUnit,
    NationalCalendar, NonWorkingDays, NonWorkingKind, RULE_VERSION, StepKind, TriggerKind, add_months, calculate,
    easter_sunday, is_in_recess,
};
use laravel::time::civil::{Date, date};

fn d(s: &str) -> Date {
    s.parse().expect("valid test date")
}

fn procedural(trigger_kind: TriggerKind, trigger: &str, length: u32) -> DeadlineRequest {
    DeadlineRequest {
        kind: DeadlineKind::Procedural,
        trigger_kind,
        trigger_date: d(trigger),
        length,
        unit: LengthUnit::BusinessDays,
        doubled_reason: None,
        substantive_nature: None,
        court: CourtRef::unknown(),
        soft_offset_days: 2,
        alternate_trigger: None,
    }
}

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
    }
}

struct Case {
    name: &'static str,
    basis: &'static str,
    request: DeadlineRequest,
    fatal: &'static str,
}

fn assert_cases(cases: Vec<Case>, calendar: &dyn NonWorkingDays) {
    for case in cases {
        let result = calculate(&case.request, calendar)
            .unwrap_or_else(|e| panic!("{} [{}]: unexpected error {e}", case.name, case.basis));
        assert_eq!(
            result.fatal_date,
            d(case.fatal),
            "{} [{}]\ntrail: {:#?}",
            case.name,
            case.basis,
            result.trail
        );
        assert!(
            result.soft_date <= result.fatal_date,
            "{}: soft date must never be after the fatal date",
            case.name
        );
        assert_eq!(result.rule_version, RULE_VERSION);
    }
}

#[test]
fn procedural_deadlines_on_the_national_calendar() {
    let federal = CourtRef::parse("4.03").unwrap();
    let state = CourtRef::parse("8.26").unwrap();

    let cases = vec![
        Case {
            // Avail. Mon 02/03/2026 → publication Tue 03/03 → day 1 Wed 04/03; 4,5,6,9,10,11,12,13,16,17,18,19,20,23,24 → 15th = Tue 24/03.
            name: "simple 15 business days from availability",
            basis: "Art. 219; Art. 224 caput, §§2º-3º CPC",
            request: procedural(TriggerKind::Availability, "2026-03-02", 15),
            fatal: "2026-03-24",
        },
        Case {
            // Publication Fri 06/03/2026 (excluded) → Mon 9(1), 10, 11, 12, Fri 13(5).
            name: "deadline starting on a Friday",
            basis: "Art. 224 caput e §3º CPC",
            request: procedural(TriggerKind::Publication, "2026-03-06", 5),
            fatal: "2026-03-13",
        },
        Case {
            // Avail. Fri 04/09/2026; Mon 07/09 is a national holiday → publication Tue 08/09 → day 1 Wed 09/09;
            // 9,10,11,14,15,16,17,18,21,22,23,24,25,28,29 → 15th = Tue 29/09.
            name: "availability on a Friday before a Monday holiday",
            basis: "Art. 224 §2º CPC; Lei 11.419/2006 Art. 4º §3º; Lei 662/1949",
            request: procedural(TriggerKind::Availability, "2026-09-04", 15),
            fatal: "2026-09-29",
        },
        Case {
            // Avail. Mon 14/12/2026 → publ. Tue 15/12 → 16(1), 17(2), 18(3); 19/12 Sat; 20/12–20/01 suspended;
            // Thu 21/01/2027(4), 22(5), 25(6), 26(7), 27(8), 28(9), 29(10), 01/02(11), 2(12), 3(13), 4(14), Fri 05/02(15).
            name: "year boundary across the Art. 220 recess",
            basis: "Art. 220 CPC",
            request: procedural(TriggerKind::Availability, "2026-12-14", 15),
            fatal: "2027-02-05",
        },
        Case {
            // Avail. Thu 14/01/2027 → publ. Fri 15/01 (a business day inside the recess) → counting resumes Thu 21/01;
            // 21, 22, 25, 26, 27 → Wed 27/01.
            name: "publication inside the recess starts counting on 21/01",
            basis: "Art. 220 e Art. 224 §3º CPC",
            request: procedural(TriggerKind::Availability, "2027-01-14", 5),
            fatal: "2027-01-27",
        },
        Case {
            // Federal court: Carnaval Mon 16/02 and Tue 17/02/2026 (Easter 05/04/2026 − 48/47 days).
            // Publication Thu 12/02 → Fri 13(1), Wed 18(2), 19(3), 20(4), Mon 23(5).
            name: "Carnaval in the Justiça Federal",
            basis: "Lei 5.010/1966, Art. 62, III",
            request: DeadlineRequest {
                court: federal.clone(),
                ..procedural(TriggerKind::Publication, "2026-02-12", 5)
            },
            fatal: "2026-02-23",
        },
        Case {
            // State court: Carnaval is not a national holiday → Fri 13(1), Mon 16(2), 17(3), 18(4), Thu 19(5).
            name: "Carnaval not applied to a state court without a local calendar",
            basis: "Lei 662/1949 (Carnaval não é feriado nacional) — TODO(legal) #25",
            request: DeadlineRequest {
                court: state.clone(),
                ..procedural(TriggerKind::Publication, "2026-02-12", 5)
            },
            fatal: "2026-02-19",
        },
        Case {
            // Federal court: Semana Santa Wed 01/04 – Sun 05/04/2026. Publication Mon 30/03 → Tue 31(1),
            // Wed 1–Sun 5 skipped, Mon 06/04(2), 7(3), 8(4), Thu 09/04(5).
            name: "Holy Week in the Justiça Federal",
            basis: "Lei 5.010/1966, Art. 62, II",
            request: DeadlineRequest {
                court: federal.clone(),
                ..procedural(TriggerKind::Publication, "2026-03-30", 5)
            },
            fatal: "2026-04-09",
        },
        Case {
            // Publication Thu 19/11/2026; Fri 20/11 is a national holiday since 2024 → Mon 23/11(1).
            name: "Consciência Negra (20/11)",
            basis: "Lei 14.759/2023",
            request: procedural(TriggerKind::Publication, "2026-11-19", 1),
            fatal: "2026-11-23",
        },
        Case {
            // Publication Fri 09/10/2026; Mon 12/10 is a national holiday → Tue 13/10(1).
            name: "Nossa Senhora Aparecida (12/10)",
            basis: "Lei 6.802/1980",
            request: procedural(TriggerKind::Publication, "2026-10-09", 1),
            fatal: "2026-10-13",
        },
        Case {
            // Publication Mon 02/03/2026, 15 days doubled = 30: March 3,4,5,6 (4); 9–13 (9); 16–20 (14); 23–27 (19);
            // 30,31 (21); April 1 (22), 2 (23), 3 (24, Good Friday is not national); 6–10 (29); Mon 13/04 (30).
            name: "doubled deadline for the Fazenda Pública",
            basis: "Art. 183 CPC",
            request: DeadlineRequest {
                doubled_reason: Some(DoubledReason::PublicTreasury),
                ..procedural(TriggerKind::Publication, "2026-03-02", 15)
            },
            fatal: "2026-04-13",
        },
        Case {
            // Sent Mon 02/03/2026 + 10 calendar days = Thu 12/03 (tacit intimation) → Fri 13(1), 16, 17, 18, Thu 19/03(5).
            name: "tacit electronic intimation",
            basis: "Lei 11.419/2006, Art. 5º §3º; Art. 231, V, CPC",
            request: procedural(TriggerKind::TacitElectronic, "2026-03-02", 5),
            fatal: "2026-03-19",
        },
        Case {
            // Sent Wed 04/03/2026 + 10 = Sat 14/03; no shift (TODO(legal)) → Mon 16(1), 17, 18, 19, Fri 20/03(5).
            name: "tacit intimation ending on a Saturday is not shifted",
            basis: "Lei 11.419/2006, Art. 5º §3º — TODO(legal)",
            request: procedural(TriggerKind::TacitElectronic, "2026-03-04", 5),
            fatal: "2026-03-20",
        },
        Case {
            // Consultation Sat 07/03/2026 → intimation Mon 09/03 → Tue 10(1), 11, 12, 13, Mon 16/03(5).
            name: "electronic consultation on a non-working day",
            basis: "Lei 11.419/2006, Art. 5º §2º",
            request: procedural(TriggerKind::Intimation, "2026-03-07", 5),
            fatal: "2026-03-16",
        },
    ];

    assert_cases(cases, &NationalCalendar);
}

#[test]
fn art_224_paragraph_1_postpones_only_start_and_end_days() {
    let fri = d("2026-03-06");
    let partial_end = FixtureCalendar::weekends_only().with(
        d("2026-03-13"),
        NonWorkingKind::PartialHours,
        "expediente encerrado mais cedo",
    );
    let partial_middle = FixtureCalendar::weekends_only().with(
        d("2026-03-11"),
        NonWorkingKind::PartialHours,
        "expediente encerrado mais cedo",
    );
    let partial_start = FixtureCalendar::weekends_only().with(
        fri,
        NonWorkingKind::PartialHours,
        "expediente iniciado depois da hora normal",
    );
    let outage_end = FixtureCalendar::weekends_only().with(
        d("2026-03-13"),
        NonWorkingKind::SystemUnavailable,
        "indisponibilidade do sistema",
    );

    // Publication Fri 06/03 → 9, 10, 11, 12, Fri 13(5); 13 closed early → Mon 16/03.
    assert_cases(
        vec![Case {
            name: "end day with partial hours",
            basis: "Art. 224 §1º CPC",
            request: procedural(TriggerKind::Publication, "2026-03-06", 5),
            fatal: "2026-03-16",
        }],
        &partial_end,
    );
    // Same, but the outage is the end day.
    assert_cases(
        vec![Case {
            name: "end day with electronic system unavailable",
            basis: "Art. 224 §1º CPC",
            request: procedural(TriggerKind::Publication, "2026-03-06", 5),
            fatal: "2026-03-16",
        }],
        &outage_end,
    );
    // Partial hours on Wed 11/03, mid-period, still counts → Fri 13/03. TODO(legal) confirm mid-period counting.
    assert_cases(
        vec![Case {
            name: "partial hours mid-period still counts",
            basis: "Art. 224 §1º CPC (só começo e vencimento)",
            request: procedural(TriggerKind::Publication, "2026-03-06", 5),
            fatal: "2026-03-13",
        }],
        &partial_middle,
    );
    // Start day Fri 06/03 partial → start Mon 09/03 → 10, 11, 12, 13, Mon 16/03(5).
    assert_cases(
        vec![Case {
            name: "start day with partial hours",
            basis: "Art. 224 §1º CPC",
            request: procedural(TriggerKind::Publication, "2026-03-06", 5),
            fatal: "2026-03-16",
        }],
        &partial_start,
    );
}

#[test]
fn start_day_postponed_into_the_recess_is_not_pushed_past_it() {
    // Art. 224 §1º + Art. 220 CPC: publication Fri 18/12/2026 with partial hours → start day Mon 21/12 (a business
    // day, though inside the recess) → counting resumes Thu 21/01/2027 → 1 business day = 21/01/2027.
    let calendar = FixtureCalendar::weekends_only().with(
        d("2026-12-18"),
        NonWorkingKind::PartialHours,
        "expediente encerrado mais cedo",
    );
    let result = calculate(&procedural(TriggerKind::Publication, "2026-12-18", 1), &calendar).unwrap();

    assert_eq!(result.start_date, d("2026-12-21"));
    assert_eq!(result.fatal_date, d("2027-01-21"));
}

#[test]
fn court_suspension_stops_counting_but_not_publication() {
    // Suspension Tue 10/03–Wed 11/03. Avail. Mon 09/03 → publication Tue 10/03 (still a business day for publication)
    // → counting: 10, 11 suspended; Thu 12(1), Fri 13(2), Mon 16(3).
    let calendar = FixtureCalendar::weekends_only().with_local_calendar().with_range(
        d("2026-03-10"),
        d("2026-03-11"),
        NonWorkingKind::DeadlineSuspension,
        "suspensão de prazos",
    );
    let result = calculate(&procedural(TriggerKind::Availability, "2026-03-09", 3), &calendar).unwrap();

    assert_eq!(result.publication_date, Some(d("2026-03-10")));
    assert_eq!(result.fatal_date, d("2026-03-16"));
    assert!(!result.has_warning("court_calendar_missing"));
}

#[test]
fn federal_justice_holidays_change_the_publication_date() {
    // Avail. Fri 18/12/2026. Federal: 19 Sat, 20/12–06/01 holidays (Art. 62, I) → publication Thu 07/01/2027.
    // State: publication Mon 21/12/2026. Both resume counting Thu 21/01/2027 → 21, 22, 25, 26, Wed 27/01(5).
    let federal = DeadlineRequest {
        court: CourtRef::parse("4.03").unwrap(),
        ..procedural(TriggerKind::Availability, "2026-12-18", 5)
    };
    let state = DeadlineRequest {
        court: CourtRef::parse("8.26").unwrap(),
        ..procedural(TriggerKind::Availability, "2026-12-18", 5)
    };

    let federal = calculate(&federal, &NationalCalendar).unwrap();
    let state = calculate(&state, &NationalCalendar).unwrap();

    assert_eq!(federal.publication_date, Some(d("2027-01-07")));
    assert_eq!(state.publication_date, Some(d("2026-12-21")));
    assert_eq!(federal.fatal_date, d("2027-01-27"));
    assert_eq!(state.fatal_date, d("2027-01-27"));
    assert!(!federal.has_warning("movable_court_holidays_not_applied"));
    assert!(state.has_warning("movable_court_holidays_not_applied"));
}

#[test]
fn substantive_deadlines_follow_civil_code_article_132() {
    let cases = vec![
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
    ];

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
    assert_eq!(
        cal.non_working_reason(&any, d("2026-03-07")).unwrap().kind,
        NonWorkingKind::Weekend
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
