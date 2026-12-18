use super::support::{Case, assert_cases, procedural};
use crate::common::dates::d;
use app::support::deadlines::{
    CourtRef, DeadlineRequest, DoubledReason, FixtureCalendar, NationalCalendar, NonWorkingKind, TriggerKind, calculate,
};

fn business_day_cases() -> Vec<Case> {
    vec![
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
    ]
}

fn recess_and_carnaval_cases() -> Vec<Case> {
    vec![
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
                court: CourtRef::parse("4.03").unwrap(),
                ..procedural(TriggerKind::Publication, "2026-02-12", 5)
            },
            fatal: "2026-02-23",
        },
    ]
}

fn carnaval_and_holy_week_cases() -> Vec<Case> {
    vec![
        Case {
            // State court: Carnaval is not a national holiday → Fri 13(1), Mon 16(2), 17(3), 18(4), Thu 19(5).
            name: "Carnaval not applied to a state court without a local calendar",
            basis: "Lei 662/1949 (Carnaval não é feriado nacional) — TODO(legal) #25",
            request: DeadlineRequest {
                court: CourtRef::parse("8.26").unwrap(),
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
                court: CourtRef::parse("4.03").unwrap(),
                ..procedural(TriggerKind::Publication, "2026-03-30", 5)
            },
            fatal: "2026-04-09",
        },
    ]
}

fn holiday_and_doubled_cases() -> Vec<Case> {
    vec![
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
    ]
}

fn intimation_cases() -> Vec<Case> {
    vec![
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
    ]
}

#[test]
fn procedural_deadlines_on_the_national_calendar() {
    let mut cases = business_day_cases();
    cases.extend(recess_and_carnaval_cases());
    cases.extend(carnaval_and_holy_week_cases());
    cases.extend(holiday_and_doubled_cases());
    cases.extend(intimation_cases());
    assert_cases(cases, &NationalCalendar);
}

fn assert_publication_case(calendar: &FixtureCalendar, name: &'static str, basis: &'static str, fatal: &'static str) {
    let request = procedural(TriggerKind::Publication, "2026-03-06", 5);
    assert_cases(
        vec![Case {
            name,
            basis,
            request,
            fatal,
        }],
        calendar,
    );
}

fn partial_hours_calendar(day: &str, kind: NonWorkingKind, reason: &str) -> FixtureCalendar {
    FixtureCalendar::weekends_only().with(d(day), kind, reason)
}

fn assert_end_day_closures() {
    let partial_end = partial_hours_calendar(
        "2026-03-13",
        NonWorkingKind::PartialHours,
        "expediente encerrado mais cedo",
    );
    let outage_end = partial_hours_calendar(
        "2026-03-13",
        NonWorkingKind::SystemUnavailable,
        "indisponibilidade do sistema",
    );

    // Publication Fri 06/03 → 9, 10, 11, 12, Fri 13(5); 13 closed early → Mon 16/03.
    assert_publication_case(
        &partial_end,
        "end day with partial hours",
        "Art. 224 §1º CPC",
        "2026-03-16",
    );
    // Same, but the outage is the end day.
    assert_publication_case(
        &outage_end,
        "end day with electronic system unavailable",
        "Art. 224 §1º CPC",
        "2026-03-16",
    );
}

fn assert_mid_period_and_start_day_closures() {
    let partial_middle = partial_hours_calendar(
        "2026-03-11",
        NonWorkingKind::PartialHours,
        "expediente encerrado mais cedo",
    );
    let partial_start = partial_hours_calendar(
        "2026-03-06",
        NonWorkingKind::PartialHours,
        "expediente iniciado depois da hora normal",
    );

    // Partial hours on Wed 11/03, mid-period, still counts → Fri 13/03. TODO(legal) confirm mid-period counting.
    assert_publication_case(
        &partial_middle,
        "partial hours mid-period still counts",
        "Art. 224 §1º CPC (só começo e vencimento)",
        "2026-03-13",
    );
    // Start day Fri 06/03 partial → start Mon 09/03 → 10, 11, 12, 13, Mon 16/03(5).
    assert_publication_case(
        &partial_start,
        "start day with partial hours",
        "Art. 224 §1º CPC",
        "2026-03-16",
    );
}

#[test]
fn art_224_paragraph_1_postpones_only_start_and_end_days() {
    assert_end_day_closures();
    assert_mid_period_and_start_day_closures();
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
