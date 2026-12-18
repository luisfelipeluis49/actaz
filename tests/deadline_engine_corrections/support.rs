use app::support::deadlines::{
    CalendarEntryRef, CalendarEntryType, CourtRef, DeadlineKind, DeadlineRequest, LengthUnit, LocalCalendarEntry,
    TriggerKind,
};
use laravel::time::civil::Date;

pub(super) fn d(s: &str) -> Date {
    s.parse().expect("valid test date")
}

pub(super) fn court(code: &str) -> CourtRef {
    CourtRef::parse(code).expect("valid court reference")
}

pub(super) fn procedural(trigger_kind: TriggerKind, trigger: &str, length: u32, court_code: &str) -> DeadlineRequest {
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
// Item 4: doubling warnings (Arts. 180, 183, 186, 229 CPC; Lei 10.259/2001 Art. 9º; Lei 12.153/2009 Art. 7º).
// ---------------------------------------------------------------------------------------------------------------
pub(super) fn warning(result: &app::support::deadlines::Calculation, code: &str) -> String {
    result
        .warnings
        .iter()
        .find(|w| w.code == code)
        .unwrap_or_else(|| panic!("missing warning {code}: {:#?}", result.warnings))
        .message
        .clone()
}

// ---------------------------------------------------------------------------------------------------------------
// Item 3: substantive deadlines ending in 20/12–20/01 (Art. 220 CPC covers procedural deadlines only).
// ---------------------------------------------------------------------------------------------------------------
pub(super) fn substantive_days(trigger: &str, days: u32, court_code: &str) -> DeadlineRequest {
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

pub(super) fn entry(key: &str, entry_type: CalendarEntryType, from: &str, to: &str, title: &str) -> LocalCalendarEntry {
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
