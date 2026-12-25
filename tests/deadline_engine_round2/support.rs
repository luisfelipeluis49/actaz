use crate::common::dates::d;
use app::support::deadlines::{
    CalendarEntryRef, CalendarEntryType, CourtCalendar, CourtRef, DeadlineKind, DeadlineRequest, LengthUnit,
    LocalCalendarEntry, TriggerKind,
};

pub(super) fn procedural(trigger_kind: TriggerKind, trigger: &str, length: u32, court_code: &str) -> DeadlineRequest {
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
        recess: None,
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
        legal_basis: "calendário de teste".to_string(),
        outage: None,
        civil_holiday: false,
    }
}

fn tjsp_2026_entries() -> Vec<LocalCalendarEntry> {
    use CalendarEntryType::{NoCourtBusiness, Recess};
    vec![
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
    ]
}

fn tjsp_2027_recess_and_carnival_entries() -> Vec<LocalCalendarEntry> {
    use CalendarEntryType::{NoCourtBusiness, PartialHours, Recess};
    vec![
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
    ]
}

fn tjsp_easter_2027_entries() -> Vec<LocalCalendarEntry> {
    use CalendarEntryType::{Holiday, NoCourtBusiness};
    vec![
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
    ]
}

/// TJSP 2026–2027 days used below, as seeded (database/seeders/court_calendar.rs), plus the City of São Paulo's
/// 25/01/2027 (Lei municipal 14.485/2007) when `capital` is set.
pub(super) fn tjsp(capital: bool) -> CourtCalendar {
    let mut entries = tjsp_2026_entries();
    entries.extend(tjsp_2027_recess_and_carnival_entries());
    entries.extend(tjsp_easter_2027_entries());
    if capital {
        entries.push(entry(
            "tjsp-2027-sp-aniversario",
            CalendarEntryType::Holiday,
            "2027-01-25",
            "2027-01-25",
            "Fundação da Cidade de São Paulo",
        ));
    }
    CourtCalendar::new(entries, [2026, 2027])
}

pub(super) fn warning(result: &app::support::deadlines::Calculation, code: &str) -> String {
    result
        .warnings
        .iter()
        .find(|w| w.code == code)
        .unwrap_or_else(|| panic!("missing warning {code}: {:#?}", result.warnings))
        .message
        .clone()
}
