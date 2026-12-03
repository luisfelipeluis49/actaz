//! Deadline engine, #81 round 2 (#103 and #104), one test group per decision. Every expected date was derived by hand
//! from a printed calendar, never by running the engine; the counting is in each test's comment. Where Gemini's own
//! example gives another date, the comment says so: the rule is followed as stated and the difference is reported.
//! Statutory text and the rule-version history: docs/domain/deadlines.md.
//!
//! The TJSP fixture below transcribes the seeded 2026–2027 TJSP days (Provimentos CSM 2.813/2025 and 2.850/2026) the
//! examples touch; `tests/deadline_round2_seeds.rs` repeats the key examples against the real seeds.

use app::support::deadlines::{
    AdoptedChannel, AlternateTrigger, CalendarEntryRef, CalendarEntryType, CourtCalendar, CourtRef, DeadlineError,
    DeadlineKind, DeadlineRequest, LengthUnit, LocalCalendarEntry, NationalCalendar, RULE_VERSION, StepKind,
    TriggerKind, calculate, touches_vacation,
};
use laravel::time::civil::Date;

fn d(s: &str) -> Date {
    s.parse().expect("valid test date")
}

fn procedural(trigger_kind: TriggerKind, trigger: &str, length: u32, court_code: &str) -> DeadlineRequest {
    DeadlineRequest {
        kind: DeadlineKind::Procedural,
        trigger_kind,
        trigger_date: d(trigger),
        length,
        unit: LengthUnit::BusinessDays,
        doubled_reason: None,
        substantive_nature: None,
        court: CourtRef::parse(court_code).expect("valid court"),
        soft_offset_days: 0,
        alternate_trigger: None,
    }
}

fn entry(key: &str, entry_type: CalendarEntryType, from: &str, to: &str, title: &str) -> LocalCalendarEntry {
    LocalCalendarEntry {
        entry_ref: CalendarEntryRef {
            entry_key: key.to_string(),
            revision: 1,
        },
        entry_type,
        starts_on: d(from),
        ends_on: d(to),
        title: title.to_string(),
        legal_basis: "calendário de teste".to_string(),
        outage: None,
        civil_holiday: false,
    }
}

/// TJSP 2026–2027 days used below, as seeded (database/seeders/court_calendar.rs), plus the City of São Paulo's
/// 25/01/2027 (Lei municipal 14.485/2007) when `capital` is set.
fn tjsp(capital: bool) -> CourtCalendar {
    use CalendarEntryType::{Holiday, NoCourtBusiness, PartialHours, Recess};
    let mut entries = vec![
        entry(
            "tjsp-2026-12-07",
            NoCourtBusiness,
            "2026-12-07",
            "2026-12-07",
            "suspensão do expediente",
        ),
        entry(
            "tjsp-2026-dia-da-justica",
            NoCourtBusiness,
            "2026-12-08",
            "2026-12-08",
            "Dia da Justiça",
        ),
        entry(
            "tjsp-2026-recesso",
            Recess,
            "2026-12-20",
            "2026-12-31",
            "Recesso forense",
        ),
        entry(
            "tjsp-2027-recesso",
            Recess,
            "2027-01-01",
            "2027-01-06",
            "Recesso forense",
        ),
        entry(
            "tjsp-2027-carnaval-seg",
            NoCourtBusiness,
            "2027-02-08",
            "2027-02-08",
            "Carnaval",
        ),
        entry(
            "tjsp-2027-carnaval-ter",
            NoCourtBusiness,
            "2027-02-09",
            "2027-02-09",
            "Carnaval",
        ),
        entry(
            "tjsp-2027-cinzas",
            PartialHours,
            "2027-02-10",
            "2027-02-10",
            "Quarta-feira de Cinzas — a partir das 13h",
        ),
        entry(
            "tjsp-2027-quinta-santa",
            NoCourtBusiness,
            "2027-03-25",
            "2027-03-25",
            "Quinta-feira Santa",
        ),
        entry(
            "tjsp-2027-sexta-paixao",
            Holiday,
            "2027-03-26",
            "2027-03-26",
            "Sexta-feira da Paixão",
        ),
    ];
    if capital {
        entries.push(entry(
            "tjsp-2027-sp-aniversario",
            Holiday,
            "2027-01-25",
            "2027-01-25",
            "Fundação da Cidade de São Paulo",
        ));
    }
    CourtCalendar::new(entries, [2026, 2027])
}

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
fn rule_version_is_bumped_for_round_two() {
    assert_eq!(RULE_VERSION, "2026-12-04.7");
}

// ---------------------------------------------------------------------------------------------------------------
// I5: CPC Art. 231 IX; Res. CNJ 455/2022 Art. 20 §3º-B ("começa a correr no quinto dia útil seguinte à confirmação").
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn electronic_citation_gemini_example_one() {
    // Confirmed Mon 08/03/2027, 15 days at the TJSP. Business days after it: Tue 09 (1), Wed 10 (2), Thu 11 (3),
    // Fri 12 (4), Mon 15/03 (5) = first counted day.
    // Counting: 15 (1), 16 (2), 17 (3), 18 (4), 19 (5), 22 (6), 23 (7), 24 (8); Thu 25/03 (Quinta-feira Santa, no
    // court business) and Fri 26/03 (Sexta-feira da Paixão) skipped; 29 (9), 30 (10), 31 (11), 01/04 (12), 02 (13),
    // 05 (14), Tue 06/04/2027 (15).
    // Gemini's example says Mon 05/04/2027: it skips 26/03 but not the TJSP's Quinta-feira Santa (25/03). Reported.
    let request = procedural(TriggerKind::ElectronicCitationConfirmed, "2027-03-08", 15, "8.26");
    let result = tjsp(false).calculate(&request).unwrap();
    assert_eq!(result.start_date, d("2027-03-12"));
    assert_eq!(result.fatal_date, d("2027-04-06"), "{:#?}", result.trail);
    assert!(warning(&result, "electronic_citation_reading").contains("15/03/2027"));
    assert!(warning(&result, "electronic_citation_reading").contains("leitura literal"));
    assert!(!result.has_warning("electronic_citation_fifth_day_suspended"));

    // National calendar only (no Quinta-feira Santa): … 24 (8), 25 (9), 26 (10), 29 (11), 30 (12), 31 (13),
    // 01/04 (14), Fri 02/04/2027 (15).
    let national = calculate(&request, &NationalCalendar).unwrap();
    assert_eq!(national.fatal_date, d("2027-04-02"));
}

#[test]
fn electronic_citation_gemini_example_two_in_the_city_of_sao_paulo() {
    // Confirmed Mon 14/12/2026, 15 days, City of São Paulo. Business days after it: Tue 15 (1), Wed 16 (2), Thu 17 (3),
    // Fri 18 (4). The TJSP recess (20/12–06/01, RITJSP Art. 116 §2º) has no court business, so the 5th business day is
    // Thu 07/01/2027, inside the Art. 220 suspension (20/12–20/01): counting starts on the first business day after
    // it, Thu 21/01/2027 (the same first counted day as Gemini's, who took 21/12 as the 5th).
    // Counting: 21 (1), 22 (2); Mon 25/01 (São Paulo's anniversary) skipped; 26 (3), 27 (4), 28 (5), 29 (6),
    // 01/02 (7), 02 (8), 03 (9), 04 (10), 05 (11); Mon 08 and Tue 09/02 (Carnaval, no court business) skipped;
    // Wed 10/02 (12; reduced hours count mid-period, Art. 224 §1º), 11 (13), 12 (14), Mon 15/02/2027 (15).
    // Gemini's example says Thu 11/02/2027: it does not skip the TJSP's Carnaval. Reported.
    let request = procedural(TriggerKind::ElectronicCitationConfirmed, "2026-12-14", 15, "8.26/1");
    let result = tjsp(true).calculate(&request).unwrap();
    assert_eq!(result.fatal_date, d("2027-02-15"), "{:#?}", result.trail);
    let first_counted = result.trail.iter().find(|s| s.kind == StepKind::Counted).unwrap();
    assert_eq!(first_counted.date, d("2027-01-21"));
    let message = warning(&result, "electronic_citation_fifth_day_suspended");
    assert!(message.contains("07/01/2027"), "{message}");
    assert!(message.contains("21/01/2027"), "{message}");
}

#[test]
fn electronic_citation_fourth_business_day_is_never_protracted() {
    // #103, I5 (rule 2026-12-04.3). Confirmed Tue 02/02/2027 at the TJSP. Business days: Wed 03 (1), Thu 04 (2),
    // Fri 05 (3); Mon 08 and Tue 09 (Carnaval) skipped; Wed 10/02 (4, reduced hours). The 5th, Thu 11/02, is the first
    // counted day: 11 (1), 12 (2), 15 (3), 16 (4), Wed 17/02/2027 (5).
    // Before this rule the reduced hours protracted the 4th day to Thu 11/02 (Art. 224 §1º) and the fatal date was
    // Thu 18/02/2027, one business day later.
    let result = tjsp(false)
        .calculate(&procedural(
            TriggerKind::ElectronicCitationConfirmed,
            "2027-02-02",
            5,
            "8.26",
        ))
        .unwrap();
    assert_eq!(result.start_date, d("2027-02-10"));
    assert_eq!(result.fatal_date, d("2027-02-17"), "{:#?}", result.trail);
    assert!(!result.trail.iter().any(|s| s.kind == StepKind::Postponed));
}

// ---------------------------------------------------------------------------------------------------------------
// I8: Art. 224 §1º CPC, reduced hours on the end day.
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn reduced_hours_on_the_end_day_recommend_the_original_date() {
    // Published Wed 03/02/2027 at the TJSP, 3 business days: Thu 04 (1), Fri 05 (2); Mon 08 and Tue 09 (Carnaval)
    // skipped; Wed 10/02 (3) has reduced hours (from 13h) → end day protracted to Thu 11/02/2027 (Art. 224 §1º).
    let result = tjsp(false)
        .calculate(&procedural(TriggerKind::Publication, "2027-02-03", 3, "8.26"))
        .unwrap();
    assert_eq!(result.fatal_date, d("2027-02-11"));
    let message = warning(&result, "end_postponed_partial_hours");
    assert!(message.contains("Vencimento adiado por expediente reduzido (art. 224, § 1º, CPC)"));
    assert!(message.contains("Em autos eletrônicos, recomenda-se protocolar até a data original (10/02/2027)"));

    // An end day moved by a holiday (not reduced hours) has no such warning: published Mon 22/03/2027, 3 days: Tue 23
    // (1), Wed 24 (2); 25 and 26 skipped; Mon 29/03 (3).
    let holiday = tjsp(false)
        .calculate(&procedural(TriggerKind::Publication, "2027-03-22", 3, "8.26"))
        .unwrap();
    assert_eq!(holiday.fatal_date, d("2027-03-29"));
    assert!(!holiday.has_warning("end_postponed_partial_hours"));
}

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

// ---------------------------------------------------------------------------------------------------------------
// F3: the same act via DJEN and a portal (Tema 1.180 STJ × Res. CNJ 455/2022): the earlier date wins.
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn duplicate_channels_gemini_example() {
    // TJSP, 15 business days.
    // DJEN: available Mon 08/03/2027 → publication Tue 09/03 → 10 (1), 11 (2), 12 (3), 15 (4), 16 (5), 17 (6), 18 (7),
    // 19 (8), 22 (9), 23 (10), 24 (11); 25 and 26/03 skipped; 29 (12), 30 (13), 31 (14), Thu 01/04/2027 (15).
    // Portal: sent Mon 08/03, not consulted → tacit Thu 18/03 (+10 calendar days) → 19 (1), 22 (2), 23 (3), 24 (4);
    // 25 and 26 skipped; 29 (5), 30 (6), 31 (7), 01/04 (8), 02 (9), 05 (10), 06 (11), 07 (12), 08 (13), 09 (14),
    // Mon 12/04/2027 (15).
    // Gemini's example gives 31/03 and 09/04: it does not skip the TJSP's Quinta-feira Santa (25/03). Reported.
    let request = DeadlineRequest {
        alternate_trigger: Some(AlternateTrigger {
            kind: TriggerKind::TacitElectronic,
            date: d("2027-03-08"),
        }),
        ..procedural(TriggerKind::Availability, "2027-03-08", 15, "8.26")
    };
    let result = tjsp(false).calculate(&request).unwrap();
    assert_eq!(result.fatal_date, d("2027-04-01"), "{:#?}", result.trail);
    let channels = result.channels.clone().expect("both channels stored");
    assert_eq!(channels.adopted, AdoptedChannel::Primary);
    assert_eq!(channels.primary_fatal_date, d("2027-04-01"));
    assert_eq!(channels.alternate_fatal_date, d("2027-04-12"));
    assert_eq!(
        warning(&result, "duplicate_channels"),
        "Duplicidade de canais (Tema 1.180 STJ × Res. CNJ 455/2022): data mais cedo adotada (01/04/2027). Data pelo \
         outro canal: 12/04/2027. Conferir certidão nos autos."
    );
    assert_eq!(result.publication_date, Some(d("2027-03-09")));
}

#[test]
fn duplicate_channels_adopt_the_portal_when_it_is_earlier() {
    // National calendar, 5 business days.
    // Portal: consulted Wed 10/03/2027 → Thu 11 (1), Fri 12 (2), Mon 15 (3), Tue 16 (4), Wed 17/03/2027 (5).
    // DJEN: available Fri 12/03 → publication Mon 15/03 → 16 (1), 17 (2), 18 (3), 19 (4), Mon 22/03/2027 (5).
    let request = DeadlineRequest {
        alternate_trigger: Some(AlternateTrigger {
            kind: TriggerKind::Intimation,
            date: d("2027-03-10"),
        }),
        ..procedural(TriggerKind::Availability, "2027-03-12", 5, "8.26")
    };
    let result = calculate(&request, &NationalCalendar).unwrap();
    assert_eq!(result.fatal_date, d("2027-03-17"));
    assert_eq!(result.channels.as_ref().unwrap().adopted, AdoptedChannel::Alternate);
    assert!(warning(&result, "duplicate_channels").contains("Data pelo outro canal: 22/03/2027"));
}

#[test]
fn duplicate_channels_need_a_gazette_primary_and_a_portal_alternate() {
    let alternate = Some(AlternateTrigger {
        kind: TriggerKind::Intimation,
        date: d("2027-03-10"),
    });
    for request in [
        DeadlineRequest {
            alternate_trigger: alternate,
            ..procedural(TriggerKind::Intimation, "2027-03-12", 5, "8.26")
        },
        DeadlineRequest {
            alternate_trigger: Some(AlternateTrigger {
                kind: TriggerKind::Publication,
                date: d("2027-03-10"),
            }),
            ..procedural(TriggerKind::Availability, "2027-03-12", 5, "8.26")
        },
        DeadlineRequest {
            kind: DeadlineKind::Substantive,
            unit: LengthUnit::Days,
            alternate_trigger: alternate,
            ..procedural(TriggerKind::Availability, "2027-03-12", 5, "8.26")
        },
    ] {
        assert_eq!(
            calculate(&request, &NationalCalendar),
            Err(DeadlineError::InvalidAlternateTrigger)
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------
// #104: STF and STJ (RISTF arts. 78 and 105; RISTJ arts. 81 and 106; Res. STF 700/2020 art. 3º).
// ---------------------------------------------------------------------------------------------------------------

/// The STF days the seeds record around the examples: recess 20/12–06/01 (RISTF art. 78 §1º), January férias 07–31/01
/// and July férias 02–31/07 (RISTF arts. 78 and 105; Portaria STF 124/2026 for July 2026).
fn stf() -> CourtCalendar {
    use CalendarEntryType::{DeadlineSuspension, Recess};
    CourtCalendar::new(
        vec![
            entry("stf-2026-recesso", Recess, "2026-12-20", "2026-12-31", "Recesso"),
            entry("stf-2027-recesso", Recess, "2027-01-01", "2027-01-06", "Recesso"),
            entry(
                "stf-2027-ferias-jan",
                DeadlineSuspension,
                "2027-01-07",
                "2027-01-31",
                "Férias coletivas",
            ),
            entry(
                "stf-2027-ferias-jul",
                DeadlineSuspension,
                "2027-07-02",
                "2027-07-31",
                "Férias coletivas",
            ),
        ],
        [],
    )
}

#[test]
fn stf_dj_do_dia_is_the_publication_date() {
    // "DJ do dia" Tue 09/03/2027 = publication date (H3) → Wed 10 (1), Thu 11 (2), Fri 12 (3), Mon 15 (4),
    // Tue 16/03/2027 (5). Same as Gemini's example.
    let result = stf()
        .calculate(&procedural(TriggerKind::Publication, "2027-03-09", 5, "1.00"))
        .unwrap();
    assert_eq!(result.fatal_date, d("2027-03-16"));
    assert_eq!(
        warning(&result, "stf_dj_do_dia"),
        "No STF, 'DJ do dia' é tratado como data de publicação (Res. STF 700/2020, art. 3º); confirme a data de \
         publicação na certidão do DJe."
    );
    assert!(!result.has_warning("stf_collective_vacation"));
}

#[test]
fn stf_gemini_h2_example_skips_holy_week_under_art_62() {
    // Gemini's H2: DJe divulgado Mon 08/03/2027 at 19h → publication Tue 09/03/2027 (Res. STF 700/2020 art. 3º),
    // 15 business days. Easter 2027 is Sun 28/03, so Lei 5.010/1966 Art. 62 II covers Wed 24 to Sun 28/03; applied at
    // the STF since rule 2026-12-04.7 (H4). Counting: 10, 11, 12 (3); 15–19 (8); 22 (9), 23 (10); 24, 25, 26
    // skipped; 29 (11), 30 (12), 31 (13), 01/04 (14), Fri 02/04/2027 (15). Same as Gemini.
    let result = calculate(
        &procedural(TriggerKind::Publication, "2027-03-09", 15, "1.00"),
        &NationalCalendar,
    )
    .unwrap();
    assert_eq!(result.fatal_date, d("2027-04-02"), "{:#?}", result.trail);
    assert!(!result.has_warning("movable_court_holidays_not_applied"));
    let holy_thursday = result.trail.iter().find(|s| s.date == d("2027-03-25")).unwrap();
    assert!(holy_thursday.legal_basis.as_deref().unwrap().contains("Art. 62, II"));
}

#[test]
fn stf_july_vacation_suspends_until_the_second_of_august() {
    // Published Tue 29/06/2027 at the STF, 5 days: Wed 30/06 (1), Thu 01/07 (2); 02/07–31/07 suspended (férias,
    // RISTF art. 105); Sun 01/08; Mon 02/08 (3), Tue 03 (4), Wed 04/08/2027 (5).
    let result = stf()
        .calculate(&procedural(TriggerKind::Publication, "2027-06-29", 5, "1.00"))
        .unwrap();
    assert_eq!(result.fatal_date, d("2027-08-04"), "{:#?}", result.trail);
    let resumed = result
        .trail
        .iter()
        .filter(|s| s.kind == StepKind::Counted)
        .nth(2)
        .unwrap();
    assert_eq!(resumed.date, d("2027-08-02"));
    assert_eq!(
        warning(&result, "stf_collective_vacation"),
        "Férias coletivas no STF (RISTF art. 105): prazos cíveis suspensos, mas prazos penais e urgentes correm \
         normalmente — confira o calendário oficial do STF."
    );
}

#[test]
fn stf_january_vacation_resumes_in_february() {
    // Published Fri 18/12/2026 at the STF, 5 days: 20/12–06/01 recess, 07/01–31/01 férias (and 20/12–20/01 Art. 220);
    // Mon 01/02 (1), 02 (2), 03 (3), 04 (4), Fri 05/02/2027 (5).
    let result = stf()
        .calculate(&procedural(TriggerKind::Publication, "2026-12-18", 5, "1.00"))
        .unwrap();
    assert_eq!(result.fatal_date, d("2027-02-05"), "{:#?}", result.trail);
    assert!(result.has_warning("stf_collective_vacation"));
}

#[test]
fn stf_portal_trigger_warns_about_personal_intimation() {
    let result = calculate(
        &procedural(TriggerKind::Intimation, "2027-03-09", 5, "1.00"),
        &NationalCalendar,
    )
    .unwrap();
    assert!(warning(&result, "stf_personal_intimation").contains("Res. STF 700/2020"));
    let tjsp = calculate(
        &procedural(TriggerKind::Intimation, "2027-03-09", 5, "8.26"),
        &NationalCalendar,
    )
    .unwrap();
    assert!(!tjsp.has_warning("stf_personal_intimation"));
    assert!(!tjsp.has_warning("stf_dj_do_dia"));
}

#[test]
fn stj_july_vacation_has_its_own_warning() {
    // Published Tue 30/06/2026 at the STJ, 5 days, with the July 2026 férias (Portaria STJ/GP 455/2026) recorded:
    // Wed 01/07 (1); 02/07–31/07 suspended; Sat 01 and Sun 02/08; Mon 03/08 (2), 04 (3), 05 (4), Thu 06/08/2026 (5).
    let calendar = CourtCalendar::new(
        vec![entry(
            "stj-2026-ferias-jul",
            CalendarEntryType::DeadlineSuspension,
            "2026-07-02",
            "2026-07-31",
            "Férias forenses",
        )],
        [],
    );
    let result = calendar
        .calculate(&procedural(TriggerKind::Publication, "2026-06-30", 5, "3.00"))
        .unwrap();
    assert_eq!(result.fatal_date, d("2026-08-06"), "{:#?}", result.trail);
    assert!(warning(&result, "stj_collective_vacation").contains("RISTJ arts. 81 e 106"));
    assert!(!result.has_warning("stf_collective_vacation"));
}

#[test]
fn vacation_windows() {
    assert!(touches_vacation(d("2027-01-15"), d("2027-01-21")));
    assert!(!touches_vacation(d("2027-01-15"), d("2027-01-20")));
    assert!(touches_vacation(d("2027-07-31"), d("2027-08-04")));
    assert!(!touches_vacation(d("2027-02-01"), d("2027-07-01")));
    assert!(touches_vacation(d("2026-11-01"), d("2028-03-01")));
}
