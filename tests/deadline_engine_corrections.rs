//! Deadline engine corrections from the #81 legal review (#98), one test group per item. Every expected date was
//! derived by hand from a printed calendar, never by running the engine; the counting is in each test's comment.
//! Statutory text and the rule-version history: docs/domain/deadlines.md.

use app::support::deadlines::{
    CalendarEntryRef, CalendarEntryType, CourtCalendar, CourtRef, DeadlineError, DeadlineKind, DeadlineRequest,
    DoubledReason, LengthUnit, LocalCalendarEntry, NationalCalendar, OutageDetails, RULE_VERSION, SubstantiveNature,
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
        substantive_nature: None,
        court: court(court_code),
        soft_offset_days: 2,
        alternate_trigger: None,
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Item 1: Lei 5.010/1966 Art. 62 "inclusive nos Tribunais Superiores".
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn art_62_applies_to_the_higher_courts_and_the_stf_but_not_to_regional_courts() {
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
        ("1.00", "2026-02-23", "STF since rule 2026-12-04.7 (#81 round 2, H4)"),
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
    for code in ["4.03", "3.00", "5.00", "6.00", "7.00", "1.00"] {
        assert!(court(code).observes_federal_justice_holidays(), "{code}");
    }
    for code in ["5.02", "6.26", "7.01", "8.26", "9.13"] {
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
        // #103, I2: the legal bans and the case-law ban are told apart (wording of the #81 round-2 decision).
        "vedação legal expressa (Leis 10.259/2001 art. 9º e 12.153/2009 art. 7º",
        "controle concentrado de constitucionalidade há vedação jurisprudencial",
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
    assert!(message.contains("Lei 9.099/1995 (vedação jurisprudencial"));
    assert!(message.contains("§2º, vedação legal"));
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
        substantive_nature: None,
        court: court(court_code),
        soft_offset_days: 2,
        alternate_trigger: None,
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

// ---------------------------------------------------------------------------------------------------------------
// Item 2: judicial vs extrajudicial substantive deadlines (Código Civil Art. 132 §1º; Art. 975 §1º CPC).
// ---------------------------------------------------------------------------------------------------------------

fn nature(request: DeadlineRequest, nature: SubstantiveNature) -> DeadlineRequest {
    DeadlineRequest {
        substantive_nature: Some(nature),
        ..request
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
        legal_basis: "Provimento CSM nº 2.813/2025".to_string(),
        outage: None,
        civil_holiday: false,
    }
}

#[test]
fn extrajudicial_deadlines_are_not_extended_by_court_only_days() {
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

    // A court-calendar holiday may also be a state civil holiday (Data Magna, 09/07); the engine cannot tell, so the
    // extrajudicial date stays on the earlier day and the warning says to check. 09/06/2026 + 30 → Thu 09/07/2026.
    let data_magna = tjsp
        .calculate(&nature(substantive_days("2026-06-09", 30, "8.26"), Extrajudicial))
        .unwrap();
    assert_eq!(data_magna.fatal_date, d("2026-07-09"));
    assert!(warning(&data_magna, "extrajudicial_court_day_not_extended").contains("feriado civil estadual"));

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

/// Owner decision 2026-12-03: a court-calendar holiday marked as a civil holiday (state or municipal law) extends an
/// extrajudicial substantive deadline (Código Civil Art. 132 §1º); a court-only one still never does.
#[test]
fn a_civil_holiday_entry_extends_an_extrajudicial_deadline() {
    use SubstantiveNature::Extrajudicial;
    let civil = |key: &str, on: &str, title: &str| LocalCalendarEntry {
        civil_holiday: true,
        ..entry(key, CalendarEntryType::Holiday, on, on, title)
    };

    // 09/06/2026 + 30 → Thu 09/07/2026, Data Magna (Lei estadual SP 9.497/1997), marked civil: extended. Fri 10/07 is
    // a court-only closure, which does not extend an extrajudicial deadline → Fri 10/07/2026.
    let tjsp = CourtCalendar::new(
        vec![
            civil("data-magna", "2026-07-09", "Data Magna"),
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
            civil("corpus-sp", "2026-06-04", "Corpus Christi (São Paulo)"),
        ],
        [2026],
    );
    let result = both
        .calculate(&nature(substantive_days("2026-05-05", 30, "8.26"), Extrajudicial))
        .unwrap();
    assert_eq!(result.fatal_date, d("2026-06-05"), "{:#?}", result.trail);
    assert!(!result.has_warning("extrajudicial_court_day_not_extended"));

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

// ---------------------------------------------------------------------------------------------------------------
// Item 5: electronic citation confirmed (CPC Art. 231 IX; Res. CNJ 455/2022 Art. 20 §§1º and 3º-B).
// ---------------------------------------------------------------------------------------------------------------

/// TJSP 2026 court days around Easter (Provimento CSM nº 2.813/2025): Thu 02/04 and Fri 03/04/2026.
fn tjsp_easter_2026() -> CourtCalendar {
    CourtCalendar::new(
        vec![
            entry(
                "quinta-santa",
                CalendarEntryType::NoCourtBusiness,
                "2026-04-02",
                "2026-04-02",
                "Quinta-feira Santa",
            ),
            entry(
                "sexta-santa",
                CalendarEntryType::Holiday,
                "2026-04-03",
                "2026-04-03",
                "Sexta-feira Santa",
            ),
        ],
        [2026],
    )
}

#[test]
fn electronic_citation_confirmed_counts_from_the_fifth_business_day() {
    // Confirmed Mon 09/03/2026. Business days after it: Tue 10 (1), Wed 11 (2), Thu 12 (3), Fri 13 (4) = excluded start
    // day, Mon 16/03 (5) = first counted day (earlier reading).
    // 15 days at the TJSP: 16–20 (5), 23–27 (10), Mon 30 (11), Tue 31 (12), Wed 01/04 (13), Thu 02 and Fri 03 court
    // days skipped, Mon 06/04 (14), Tue 07/04/2026 (15). (The literal reading would end one business day later, 08/04.)
    let request = procedural(TriggerKind::ElectronicCitationConfirmed, "2026-03-09", 15, "8.26");
    let tjsp = tjsp_easter_2026().calculate(&request).unwrap();
    assert_eq!(tjsp.start_date, d("2026-03-13"));
    assert_eq!(tjsp.fatal_date, d("2026-04-07"));
    let message = warning(&tjsp, "electronic_citation_reading");
    assert!(message.contains("16/03/2026"));
    assert!(message.contains("leitura literal"));
    assert!(
        tjsp.trail
            .iter()
            .any(|s| s.legal_basis.as_deref() == Some("Art. 231, IX, CPC; Res. CNJ 455/2022, Art. 20, §3º-B"))
    );

    // Without the TJSP calendar: … Wed 01/04 (13), Thu 02/04 (14), Fri 03/04/2026 (15).
    let national = calculate(&request, &NationalCalendar).unwrap();
    assert_eq!(national.fatal_date, d("2026-04-03"));

    // Confirmed on Sat 07/03/2026 → considered Mon 09/03 (Res. 455 Art. 20 §1º) → same result as above.
    let saturday = tjsp_easter_2026()
        .calculate(&procedural(
            TriggerKind::ElectronicCitationConfirmed,
            "2026-03-07",
            15,
            "8.26",
        ))
        .unwrap();
    assert_eq!(saturday.start_date, d("2026-03-13"));
    assert_eq!(saturday.fatal_date, d("2026-04-07"));
}

// ---------------------------------------------------------------------------------------------------------------
// Item 6: system outages (Res. CNJ 185/2013 Art. 11, "ou"; Res. CNJ 455/2022 Art. 8º; Lei 11.419/2006 Art. 10 §2º).
// ---------------------------------------------------------------------------------------------------------------

fn outage(day: &str, details: Option<OutageDetails>) -> LocalCalendarEntry {
    LocalCalendarEntry {
        outage: details,
        civil_holiday: false,
        ..entry(
            &format!("outage-{day}"),
            CalendarEntryType::SystemUnavailability,
            day,
            day,
            "eproc indisponível",
        )
    }
}

fn minutes(daytime_minutes: u32) -> Option<OutageDetails> {
    Some(OutageDetails {
        daytime_minutes,
        ..OutageDetails::default()
    })
}

fn late_night() -> Option<OutageDetails> {
    Some(OutageDetails {
        late_night: true,
        ..OutageDetails::default()
    })
}

fn granted() -> Option<OutageDetails> {
    Some(OutageDetails {
        extension_granted: true,
        ..OutageDetails::default()
    })
}

#[test]
fn an_outage_extends_a_deadline_only_when_it_qualifies() {
    // Published Thu 05/03/2026, 5 business days at the TJSP: Fri 06 (1), Mon 09 (2), Tue 10 (3), Wed 11 (4),
    // Thu 12/03/2026 (5) = end day. A qualifying outage on 12/03 moves it to Fri 13/03/2026.
    let request = procedural(TriggerKind::Publication, "2026-03-05", 5, "8.26");
    let fatal = |entries: Vec<LocalCalendarEntry>| CourtCalendar::new(entries, [2026]).calculate(&request).unwrap();

    // 23h15–23h30 on 12/03: an outage between 23h and 24h qualifies (Art. 11 II) → 13/03, with the "e" warning.
    let late = fatal(vec![outage("2026-03-12", late_night())]);
    assert_eq!(late.fatal_date, d("2026-03-13"));
    assert!(warning(&late, "outage_extension_reading").contains("12/03/2026"));

    // 45 minutes at 14h: not more than 60 minutes → no extension (12/03), and a warning says why.
    let short = fatal(vec![outage("2026-03-12", minutes(45))]);
    assert_eq!(short.fatal_date, d("2026-03-12"));
    assert!(warning(&short, "outage_not_qualifying").contains("45 min"));

    // Exactly 60 minutes is not "superior a 60" → 12/03. 61 minutes → 13/03.
    assert_eq!(
        fatal(vec![outage("2026-03-12", minutes(60))]).fatal_date,
        d("2026-03-12")
    );
    assert_eq!(
        fatal(vec![outage("2026-03-12", minutes(61))]).fatal_date,
        d("2026-03-13")
    );

    // A court act grants the extension even for 10 minutes → 13/03, no "e" warning.
    let act = fatal(vec![outage(
        "2026-03-12",
        Some(OutageDetails {
            daytime_minutes: 10,
            extension_granted: true,
            ..OutageDetails::default()
        }),
    )]);
    assert_eq!(act.fatal_date, d("2026-03-13"));
    assert!(!act.has_warning("outage_extension_reading"));

    // Both conditions (90 minutes and 23h–24h) → 13/03 under either reading, so no warning.
    let both = fatal(vec![outage(
        "2026-03-12",
        Some(OutageDetails {
            daytime_minutes: 90,
            late_night: true,
            extension_granted: false,
        }),
    )]);
    assert_eq!(both.fatal_date, d("2026-03-13"));
    assert!(!both.has_warning("outage_extension_reading"));

    // An entry recorded before #98 (no details) keeps its effect: treated as granted → 13/03.
    let legacy = fatal(vec![outage("2026-03-12", None)]);
    assert_eq!(legacy.fatal_date, d("2026-03-13"));
    assert!(!legacy.has_warning("outage_extension_reading"));
    assert!(!legacy.has_warning("outage_not_qualifying"));
}

#[test]
fn consecutive_outage_days_extend_to_the_first_day_without_a_qualifying_outage() {
    // Lei 11.419/2006 Art. 10 §2º: extended "para o primeiro dia útil seguinte à resolução do problema".
    // End day Thu 12/03/2026 (as above).
    let request = procedural(TriggerKind::Publication, "2026-03-05", 5, "8.26");

    // 12/03 (23h–24h) and Fri 13/03 (act grants) → Sat, Sun → Mon 16/03/2026.
    let two = CourtCalendar::new(
        vec![outage("2026-03-12", late_night()), outage("2026-03-13", granted())],
        [2026],
    )
    .calculate(&request)
    .unwrap();
    assert_eq!(two.fatal_date, d("2026-03-16"));

    // 12/03 qualifies, 13/03 only 45 minutes (does not qualify) → Fri 13/03/2026.
    let one = CourtCalendar::new(
        vec![outage("2026-03-12", late_night()), outage("2026-03-13", minutes(45))],
        [2026],
    )
    .calculate(&request)
    .unwrap();
    assert_eq!(one.fatal_date, d("2026-03-13"));
    assert!(one.has_warning("outage_not_qualifying"));
}

// ---------------------------------------------------------------------------------------------------------------
// Item 7: an outage that postpones the start day (Art. 224 §1º CPC) also shows the earlier fatal date.
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn an_outage_on_the_start_day_shows_the_earlier_fatal_date() {
    // Published Fri 27/11/2026 with a qualifying outage (eproc 08h00–10h40, 160 minutes) → start day Mon 30/11
    // (excluded): Tue 01/12 (1), Wed 02 (2), Thu 03 (3), Fri 04 (4), Mon 07/12/2026 (5).
    // Without the postponement: start Fri 27/11 → Mon 30/11 (1), 01, 02, 03, Fri 04/12/2026 (5).
    let request = procedural(TriggerKind::Publication, "2026-11-27", 5, "8.26");
    let calendar = CourtCalendar::new(vec![outage("2026-11-27", minutes(160))], [2026]);

    let result = calendar.calculate(&request).unwrap();
    assert_eq!(result.start_date, d("2026-11-30"));
    assert_eq!(result.fatal_date, d("2026-12-07"));
    let message = warning(&result, "start_postponed_by_outage");
    assert!(message.contains("04/12/2026"));
    assert!(message.contains("07/12/2026"));
    assert_eq!(result.rule_version, RULE_VERSION);

    // An entry recorded before #98 (treated as granted) postpones the same way and shows the same alternative.
    let legacy = CourtCalendar::new(vec![outage("2026-11-27", None)], [2026])
        .calculate(&request)
        .unwrap();
    assert_eq!(legacy.fatal_date, d("2026-12-07"));
    assert!(warning(&legacy, "start_postponed_by_outage").contains("04/12/2026"));

    // Partial hours on the start day also postpone it (Art. 224 §1º), but item 7 is about outages only.
    let partial = CourtCalendar::new(
        vec![entry(
            "cinzas",
            CalendarEntryType::PartialHours,
            "2026-11-27",
            "2026-11-27",
            "Expediente a partir das 13h",
        )],
        [2026],
    )
    .calculate(&request)
    .unwrap();
    assert_eq!(partial.fatal_date, d("2026-12-07"));
    assert!(!partial.has_warning("start_postponed_by_outage"));

    // A non-qualifying outage (45 minutes) does not postpone the start: fatal Fri 04/12/2026, no alternative needed.
    let short = CourtCalendar::new(vec![outage("2026-11-27", minutes(45))], [2026])
        .calculate(&request)
        .unwrap();
    assert_eq!(short.fatal_date, d("2026-12-04"));
    assert!(!short.has_warning("start_postponed_by_outage"));
    assert!(short.has_warning("outage_not_qualifying"));
}
