//! Per-court calendar (#25) applied by the deadline engine (AGENTS.md rule 5). Every expected date was derived by
//! hand from a printed 2026 calendar; the derivation is in each test's comment. Rules: docs/domain/court-calendar.md.

use app::support::deadlines::{
    CalendarEntryRef, CalendarEntryType, CourtCalendar, CourtRef, DeadlineKind, DeadlineRequest, LengthUnit,
    LocalCalendarEntry, NationalCalendar, StepKind, TriggerKind, calculate,
};
use laravel::time::civil::Date;

fn d(s: &str) -> Date {
    s.parse().expect("valid test date")
}

fn tjsp() -> CourtRef {
    CourtRef::parse("8.26").unwrap()
}

fn request(trigger_kind: TriggerKind, trigger: &str, length: u32) -> DeadlineRequest {
    DeadlineRequest {
        kind: DeadlineKind::Procedural,
        trigger_kind,
        trigger_date: d(trigger),
        length,
        unit: LengthUnit::BusinessDays,
        doubled_reason: None,
        substantive_nature: None,
        court: tjsp(),
        soft_offset_days: 2,
        alternate_trigger: None,
        recess: None,
    }
}

fn entry(
    key: &str,
    entry_type: CalendarEntryType,
    from: &str,
    to: &str,
    title: &str,
    basis: &str,
) -> LocalCalendarEntry {
    LocalCalendarEntry {
        entry_ref: CalendarEntryRef {
            entry_key: key.to_string(),
            revision: 1,
        },
        entry_type,
        starts_on: d(from),
        ends_on: d(to),
        title: title.to_string(),
        legal_basis: basis.to_string(),
        outage: None,
        civil_holiday: false,
    }
}

/// TJSP statewide days in July 2026 (Provimento CSM nº 2.813/2025, as listed by TJSP's own feed; spike 0008 §8).
fn tjsp_july_2026() -> CourtCalendar {
    CourtCalendar::new(
        vec![
            entry(
                "data-magna",
                CalendarEntryType::Holiday,
                "2026-07-09",
                "2026-07-09",
                "Data Magna do Estado de São Paulo",
                "Provimento CSM nº 2.813/2025",
            ),
            entry(
                "ponte-10-07",
                CalendarEntryType::NoCourtBusiness,
                "2026-07-10",
                "2026-07-10",
                "Suspensão do expediente",
                "Provimento CSM nº 2.813/2025",
            ),
        ],
        [2026],
    )
}

/// The two July 2026 entry revisions the trail must record (both revision 1).
fn july_2026_entry_refs() -> Vec<CalendarEntryRef> {
    vec![
        CalendarEntryRef {
            entry_key: "data-magna".into(),
            revision: 1,
        },
        CalendarEntryRef {
            entry_key: "ponte-10-07".into(),
            revision: 1,
        },
    ]
}

#[test]
fn deadline_crossing_a_tjsp_local_holiday_skips_it() {
    // Art. 216 and 219 CPC: court holidays and days without forensic business are not counted.
    // Availability Mon 06/07/2026 → publication Tue 07/07 (Art. 224 §2º) → start day excluded.
    // Count: Wed 08 (1), Thu 09 Data Magna skipped, Fri 10 no business skipped, Mon 13 (2), Tue 14 (3), Wed 15 (4),
    // Thu 16/07 (5). National-only: 08, 09, 10, 13, 14 → Tue 14/07.
    let calendar = tjsp_july_2026();
    let local = calendar
        .calculate(&request(TriggerKind::Availability, "2026-07-06", 5))
        .unwrap();
    let national = calculate(&request(TriggerKind::Availability, "2026-07-06", 5), &NationalCalendar).unwrap();

    assert_eq!(local.publication_date, Some(d("2026-07-07")));
    assert_eq!(local.fatal_date, d("2026-07-16"));
    assert_eq!(national.fatal_date, d("2026-07-14"));

    let skipped: Vec<_> = local.trail.iter().filter(|s| s.kind == StepKind::Skipped).collect();
    assert!(skipped.iter().any(|s| s.date == d("2026-07-09")
        && s.description.contains("Data Magna")
        && s.legal_basis.as_deref() == Some("Provimento CSM nº 2.813/2025")));
    assert!(skipped.iter().any(|s| s.date == d("2026-07-10")));

    // A configured court year removes both "calendar not configured" warnings.
    assert!(!local.has_warning("court_calendar_missing"));
    assert!(!local.has_warning("movable_court_holidays_not_applied"));
    assert!(!local.has_warning("court_calendar_year_missing"));

    // The trail records which entry revisions were in force (spike 0008 §7.6).
    assert_eq!(local.calendar_entries, july_2026_entry_refs());
}

#[test]
fn a_suspension_range_stops_counting_but_not_publication() {
    // TJSP Comunicado Conjunto 466/2026 suspended deadlines in some varas 22–26/06/2026 (court open).
    // Availability Fri 19/06 → Sat, Sun → publication Mon 22/06: a suspension day is still a business day for
    // Art. 224 §2º (TODO(legal) L4). Counting: 23–26 suspended, Mon 29 (1), Tue 30 (2), Wed 01/07/2026 (3).
    // National-only: 23, 24, 25 → Thu 25/06.
    let calendar = CourtCalendar::new(
        vec![entry(
            "cc-466",
            CalendarEntryType::DeadlineSuspension,
            "2026-06-22",
            "2026-06-26",
            "Migração SAJ → eproc",
            "Comunicado Conjunto nº 466/2026",
        )],
        [2026],
    );

    let result = calendar
        .calculate(&request(TriggerKind::Availability, "2026-06-19", 3))
        .unwrap();

    assert_eq!(result.publication_date, Some(d("2026-06-22")));
    assert_eq!(result.fatal_date, d("2026-07-01"));
    assert_eq!(
        result
            .trail
            .iter()
            .filter(|s| s.kind == StepKind::Skipped && s.description.contains("suspensão de prazos"))
            .count(),
        4
    );
}

fn eproc_outage() -> CourtCalendar {
    // TJSP Comunicado 84328: eproc unavailable for more than 60 minutes, 08h00–10h40 on Fri 27/11/2026.
    CourtCalendar::new(
        vec![entry(
            "eproc-27-11",
            CalendarEntryType::SystemUnavailability,
            "2026-11-27",
            "2026-11-27",
            "eproc indisponível das 08h00 às 10h40",
            "Comunicado TJSP 84328; CPC Art. 224 §1º; Lei 11.419/2006, Art. 10 §2º",
        )],
        [2026],
    )
}

#[test]
fn an_outage_on_the_end_day_postpones_only_the_end_day() {
    // Art. 224 §1º CPC: "houver indisponibilidade da comunicação eletrônica" on the vencimento → next business day.
    // Published Mon 23/11/2026, 4 days: Tue 24 (1), Wed 25 (2), Thu 26 (3), Fri 27 (4) = outage → Mon 30/11/2026.
    let result = eproc_outage()
        .calculate(&request(TriggerKind::Publication, "2026-11-23", 4))
        .unwrap();

    assert_eq!(result.fatal_date, d("2026-11-30"));
    assert!(result.trail.iter().any(|s| s.kind == StepKind::Postponed
        && s.date == d("2026-11-30")
        && s.legal_basis.as_deref() == Some("Art. 224 §1º CPC")));
}

#[test]
fn an_outage_on_the_start_day_postpones_only_the_start_day() {
    // Art. 224 §1º CPC also protracts the dia do começo. Published Fri 27/11/2026 (outage) → start Mon 30/11,
    // excluded. Count: Tue 01/12 (1), Wed 02 (2), Thu 03 (3), Fri 04 (4), Mon 07/12/2026 (5).
    // Without the outage: Mon 30/11 (1) … Fri 04/12 (5).
    let result = eproc_outage()
        .calculate(&request(TriggerKind::Publication, "2026-11-27", 5))
        .unwrap();
    let national = calculate(&request(TriggerKind::Publication, "2026-11-27", 5), &NationalCalendar).unwrap();

    assert_eq!(result.start_date, d("2026-11-30"));
    assert_eq!(result.fatal_date, d("2026-12-07"));
    assert_eq!(national.fatal_date, d("2026-12-04"));
}

#[test]
fn an_outage_in_the_middle_of_the_period_is_still_counted() {
    // Spike 0008 §7.4: an outage never skips a day mid-period (that would make the date later, the unsafe direction).
    // Published Mon 23/11/2026, 5 days: 24, 25, 26, Fri 27 outage counted (4), Mon 30/11/2026 (5).
    let result = eproc_outage()
        .calculate(&request(TriggerKind::Publication, "2026-11-23", 5))
        .unwrap();

    assert_eq!(result.fatal_date, d("2026-11-30"));
    assert!(
        result
            .trail
            .iter()
            .any(|s| s.kind == StepKind::Counted && s.date == d("2026-11-27"))
    );
}

#[test]
fn partial_hours_on_a_weekend_have_no_effect() {
    // Art. 216 CPC: a Saturday is already not a business day; a partial-hours entry on it changes nothing.
    // Published Fri 13/11/2026, 1 day: Mon 16/11/2026.
    let calendar = CourtCalendar::new(
        vec![entry(
            "sabado",
            CalendarEntryType::PartialHours,
            "2026-11-14",
            "2026-11-14",
            "Expediente reduzido",
            "teste",
        )],
        [2026],
    );

    let result = calendar
        .calculate(&request(TriggerKind::Publication, "2026-11-13", 1))
        .unwrap();

    assert_eq!(result.fatal_date, d("2026-11-16"));
}

#[test]
fn a_year_without_a_complete_calendar_is_flagged() {
    // TJSP recess 20–31/12/2026 (RITJSP Art. 116 §2º). Available Mon 14/12/2026, 15 days, ends in 2027 (see
    // deadline_engine/): the 2027 calendar is not marked complete here, so the result warns.
    let calendar = CourtCalendar::new(
        vec![entry(
            "recesso-2026",
            CalendarEntryType::Recess,
            "2026-12-20",
            "2026-12-31",
            "Recesso forense",
            "RITJSP, Art. 116, §2º",
        )],
        [2026],
    );

    let result = calendar
        .calculate(&request(TriggerKind::Availability, "2026-12-14", 15))
        .unwrap();

    assert_eq!(result.fatal_date, d("2027-02-05"));
    assert!(!result.has_warning("court_calendar_missing"));
    let warning = result
        .warnings
        .iter()
        .find(|w| w.code == "court_calendar_year_missing")
        .unwrap();
    assert!(warning.message.contains("2027"));
    assert!(!warning.message.contains("2026"));
}

#[test]
fn a_court_without_a_complete_year_keeps_the_missing_calendar_warning() {
    let calendar = CourtCalendar::new(Vec::new(), []);

    let result = calendar
        .calculate(&request(TriggerKind::Publication, "2026-03-02", 5))
        .unwrap();

    assert!(result.has_warning("court_calendar_missing"));
    assert!(result.has_warning("movable_court_holidays_not_applied"));
    assert!(result.calendar_entries.is_empty());
}

#[test]
fn records_specific_entries_are_not_applied_but_reported() {
    // Medium unknown: an electronic-only suspension is not applied (earlier date, conservative) and is reported.
    // Published Mon 23/11/2026, 4 days → Fri 27/11/2026, as with no calendar at all.
    let restricted = entry(
        "eletronicos",
        CalendarEntryType::DeadlineSuspension,
        "2026-11-24",
        "2026-11-25",
        "Suspensão só para autos eletrônicos",
        "teste",
    );
    let calendar = CourtCalendar::new(Vec::new(), [2026]).with_records_specific(vec![restricted]);

    let result = calendar
        .calculate(&request(TriggerKind::Publication, "2026-11-23", 4))
        .unwrap();

    assert_eq!(result.fatal_date, d("2026-11-27"));
    assert!(result.has_warning("court_calendar_records_specific"));
}
