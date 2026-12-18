use super::support::{entry, procedural, tjsp, warning};
use crate::common::dates::d;
use app::support::deadlines::{
    AdoptedChannel, AlternateTrigger, CalendarEntryType, CourtCalendar, DeadlineError, DeadlineKind, DeadlineRequest,
    LengthUnit, NationalCalendar, StepKind, TriggerKind, calculate, touches_vacation,
};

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
