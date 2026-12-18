use super::support::{entry, procedural, warning};
use crate::common::dates::d;
use app::support::deadlines::{
    Calculation, CalendarEntryType, CourtCalendar, DeadlineRequest, LocalCalendarEntry, NationalCalendar,
    OutageDetails, RULE_VERSION, TriggerKind, calculate,
};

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

/// Published Thu 05/03/2026, 5 business days at the TJSP: Fri 06 (1), Mon 09 (2), Tue 10 (3), Wed 11 (4),
/// Thu 12/03/2026 (5) = end day. The outages given here fall on that end day.
fn fatal_with_outages(entries: Vec<LocalCalendarEntry>) -> Calculation {
    let request = procedural(TriggerKind::Publication, "2026-03-05", 5, "8.26");
    CourtCalendar::new(entries, [2026]).calculate(&request).unwrap()
}

fn assert_late_night_and_duration_thresholds() {
    // 23h15–23h30 on 12/03: an outage between 23h and 24h qualifies (Art. 11 II) → 13/03, with the "e" warning.
    let late = fatal_with_outages(vec![outage("2026-03-12", late_night())]);
    assert_eq!(late.fatal_date, d("2026-03-13"));
    assert!(warning(&late, "outage_extension_reading").contains("12/03/2026"));

    // 45 minutes at 14h: not more than 60 minutes → no extension (12/03), and a warning says why.
    let short = fatal_with_outages(vec![outage("2026-03-12", minutes(45))]);
    assert_eq!(short.fatal_date, d("2026-03-12"));
    assert!(warning(&short, "outage_not_qualifying").contains("45 min"));

    // Exactly 60 minutes is not "superior a 60" → 12/03. 61 minutes → 13/03.
    assert_eq!(
        fatal_with_outages(vec![outage("2026-03-12", minutes(60))]).fatal_date,
        d("2026-03-12")
    );
    assert_eq!(
        fatal_with_outages(vec![outage("2026-03-12", minutes(61))]).fatal_date,
        d("2026-03-13")
    );
}

fn assert_granted_and_legacy_outages() {
    // A court act grants the extension even for 10 minutes → 13/03, no "e" warning.
    let act = fatal_with_outages(vec![outage(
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
    let both = fatal_with_outages(vec![outage(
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
    let legacy = fatal_with_outages(vec![outage("2026-03-12", None)]);
    assert_eq!(legacy.fatal_date, d("2026-03-13"));
    assert!(!legacy.has_warning("outage_extension_reading"));
    assert!(!legacy.has_warning("outage_not_qualifying"));
}

#[test]
fn an_outage_extends_a_deadline_only_when_it_qualifies() {
    assert_late_night_and_duration_thresholds();
    assert_granted_and_legacy_outages();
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

    assert_partial_hours_and_short_outage_do_not_show_the_alternative(&request);
}

fn assert_partial_hours_and_short_outage_do_not_show_the_alternative(request: &DeadlineRequest) {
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
    .calculate(request)
    .unwrap();
    assert_eq!(partial.fatal_date, d("2026-12-07"));
    assert!(!partial.has_warning("start_postponed_by_outage"));

    // A non-qualifying outage (45 minutes) does not postpone the start: fatal Fri 04/12/2026, no alternative needed.
    let short = CourtCalendar::new(vec![outage("2026-11-27", minutes(45))], [2026])
        .calculate(request)
        .unwrap();
    assert_eq!(short.fatal_date, d("2026-12-04"));
    assert!(!short.has_warning("start_postponed_by_outage"));
    assert!(short.has_warning("outage_not_qualifying"));
}
