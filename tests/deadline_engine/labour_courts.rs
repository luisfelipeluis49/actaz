//! Citations in the Justiça do Trabalho (#429, docs/domain/deadlines.md §2c): CLT arts. 775 and 775-A first, the CPC
//! as support through CLT art. 769. Only the words change, never a date. Dates were counted by hand.

use super::support::procedural;
use crate::common::dates::d;
use app::support::deadlines::{
    AlternateTrigger, Calculation, CourtRef, DeadlineKind, DeadlineRequest, DoubledReason, FixtureCalendar, LengthUnit,
    NationalCalendar, NonWorkingDays, NonWorkingKind, StepKind, TriggerKind, calculate,
};

const TRT2: (u8, u8) = (5, 2);
const TJSP: (u8, u8) = (8, 26);

fn at((segment, tribunal): (u8, u8), request: DeadlineRequest) -> DeadlineRequest {
    DeadlineRequest {
        court: CourtRef::new(segment, tribunal),
        ..request
    }
}

fn count(request: &DeadlineRequest, calendar: &dyn NonWorkingDays) -> Calculation {
    calculate(request, calendar).expect("calculation")
}

/// The articles of the trail, each once, in the order they first appear.
fn cited(calculation: &Calculation) -> Vec<&str> {
    let mut seen: Vec<&str> = Vec::new();
    for basis in calculation.trail.iter().filter_map(|step| step.legal_basis.as_deref()) {
        if !seen.contains(&basis) {
            seen.push(basis);
        }
    }
    seen
}

fn warning_message<'a>(calculation: &'a Calculation, code: &str) -> &'a str {
    let warning = calculation.warnings.iter().find(|w| w.code == code);
    &warning.unwrap_or_else(|| panic!("no warning {code}")).message
}

/// Available Mon 14/12/2026, 15 days: publication Tue 15/12; 16, 17, 18 (3); 19/12 Saturday; 20/12–20/01 suspended;
/// 21, 22 (5), 25–29 (10), 01–05/02 (15). Fatal Fri 05/02/2027 in both courts (no Art. 62 days in either).
fn year_end() -> DeadlineRequest {
    procedural(TriggerKind::Availability, "2026-12-14", 15)
}

#[test]
fn a_trt_deadline_over_the_year_end_recess_cites_the_clt() {
    let result = count(&at(TRT2, year_end()), &NationalCalendar);
    assert_eq!(result.fatal_date, d("2027-02-05"));
    assert_eq!(
        cited(&result),
        [
            "Art. 224 §2º CPC c/c art. 769 CLT; Lei 11.419/2006, Art. 4º §3º",
            "Art. 775 CLT; Art. 224, caput, CPC c/c art. 769 CLT",
            "Art. 775 CLT; Art. 219 CPC c/c art. 769 CLT",
            "Art. 216 CPC c/c art. 769 CLT",
            "Art. 775-A CLT; Art. 220 CPC c/c art. 769 CLT",
        ]
    );
    let message = warning_message(&result, "court_calendar_missing");
    assert!(message.contains("o recesso do Art. 775-A CLT"), "{message}");
}

#[test]
fn a_tj_deadline_with_the_same_dates_keeps_the_cpc() {
    let result = count(&at(TJSP, year_end()), &NationalCalendar);
    assert_eq!(result.fatal_date, d("2027-02-05"));
    assert_eq!(
        cited(&result),
        [
            "Art. 224 §2º CPC; Lei 11.419/2006, Art. 4º §3º",
            "Art. 224, caput, CPC",
            "Art. 219 CPC",
            "Art. 216 CPC",
            "Art. 220 CPC",
        ]
    );
    let message = warning_message(&result, "court_calendar_missing");
    assert!(message.contains("o recesso do Art. 220 CPC"), "{message}");
}

/// Hearing Thu 28/01/2027, 10 days back: 27, 26, 25, 22, 21 (5); 20/01–20/12 suspended; 18, 17, 16, 15, 14 (10).
#[test]
fn a_backward_count_in_a_trt_cites_the_clt() {
    let request = at(TRT2, procedural(TriggerKind::BackwardFromEvent, "2027-01-28", 10));
    let result = count(&request, &NationalCalendar);
    assert_eq!(result.fatal_date, d("2026-12-14"));
    assert_eq!(
        cited(&result),
        [
            "Art. 775 CLT; Art. 224, caput, CPC c/c art. 769 CLT",
            "Art. 775 CLT; Art. 219 CPC c/c art. 769 CLT",
            "Art. 216 CPC c/c art. 769 CLT",
            "Art. 775-A CLT; Art. 220 CPC c/c art. 769 CLT",
            "Art. 775 CLT; Arts. 219 e 224 CPC c/c art. 769 CLT (contagem para trás)",
        ]
    );
    let message = warning_message(&result, "backward_deadline");
    assert!(message.contains("o recesso do Art. 775-A CLT"), "{message}");
}

/// The TST (5.00) is a labour court and also a higher court: published Thu 12/02/2026, 5 days, Carnaval 16–17/02
/// skipped (Lei 5.010/1966 Art. 62 III, its own statute): 13, 18, 19, 20, Mon 23/02.
#[test]
fn the_tst_cites_the_clt_and_keeps_its_own_holidays() {
    let request = at((5, 0), procedural(TriggerKind::Publication, "2026-02-12", 5));
    let result = count(&request, &NationalCalendar);
    assert_eq!(result.fatal_date, d("2026-02-23"));
    assert_eq!(
        cited(&result),
        [
            "Art. 231, VII, CPC c/c art. 769 CLT",
            "Art. 775 CLT; Art. 224, caput, CPC c/c art. 769 CLT",
            "Art. 775 CLT; Art. 219 CPC c/c art. 769 CLT",
            "Art. 216 CPC c/c art. 769 CLT",
            "Lei 5.010/1966, Art. 62, III",
        ]
    );
}

/// Every trigger, a Saturday intimation and citation, and days with reduced hours, so every citation the engine
/// writes shows up.
fn every_shape() -> Vec<DeadlineRequest> {
    let monday = |kind| procedural(kind, "2026-12-07", 8);
    let mut requests = vec![
        monday(TriggerKind::Availability),
        monday(TriggerKind::Publication),
        monday(TriggerKind::Intimation),
        monday(TriggerKind::TacitElectronic),
        monday(TriggerKind::Manual),
        monday(TriggerKind::ElectronicCitationConfirmed),
        procedural(TriggerKind::Intimation, "2026-12-05", 8),
        procedural(TriggerKind::ElectronicCitationConfirmed, "2026-12-05", 8),
        procedural(TriggerKind::BackwardFromEvent, "2027-02-01", 8),
    ];
    requests.push(DeadlineRequest {
        alternate_trigger: Some(AlternateTrigger {
            kind: TriggerKind::Intimation,
            date: d("2026-12-04"),
        }),
        ..monday(TriggerKind::Availability)
    });
    requests
}

fn partial_hours() -> FixtureCalendar {
    ["2026-12-07", "2026-12-17", "2027-01-21"]
        .into_iter()
        .fold(FixtureCalendar::national(), |calendar, date| {
            calendar.with(d(date), NonWorkingKind::PartialHours, "expediente reduzido")
        })
}

fn dates(calculation: &Calculation) -> Vec<(StepKind, String)> {
    calculation
        .trail
        .iter()
        .map(|step| (step.kind, step.date.to_string()))
        .collect()
}

#[test]
fn a_labour_court_counts_the_same_days_and_names_the_clt_wherever_it_names_the_cpc() {
    let calendar = partial_hours();
    for request in every_shape() {
        let labour = count(&at(TRT2, request.clone()), &calendar);
        let state = count(&at(TJSP, request.clone()), &calendar);
        assert_eq!(labour.fatal_date, state.fatal_date, "{request:?}");
        assert_eq!(dates(&labour), dates(&state), "{request:?}");
        for basis in cited(&labour) {
            assert!(!basis.contains("CPC") || basis.contains("CLT"), "{basis}: {request:?}");
        }
        for basis in cited(&state) {
            assert!(!basis.contains("CLT"), "{basis}: {request:?}");
        }
    }
}

#[test]
fn only_the_justica_do_trabalho_cites_the_clt() {
    for court in [CourtRef::new(4, 3), CourtRef::new(3, 0), CourtRef::unknown()] {
        let request = DeadlineRequest { court, ..year_end() };
        let result = count(&request, &NationalCalendar);
        assert!(cited(&result).iter().all(|basis| !basis.contains("CLT")), "{result:#?}");
    }
    let labour_court = CourtRef::parse("0001234-56.2026.5.02.0311").expect("CNJ number of a labour court");
    assert!(labour_court.is_labour_justice());
}

/// The doubling stays as the user chose it: whether each CPC doubling applies in labour procedure is open (§2c).
#[test]
fn the_doubling_step_keeps_its_own_article() {
    let request = DeadlineRequest {
        doubled_reason: Some(DoubledReason::PublicTreasury),
        ..at(TRT2, year_end())
    };
    let result = count(&request, &NationalCalendar);
    let doubled = result.trail.iter().find(|step| step.kind == StepKind::Doubled);
    assert_eq!(
        doubled.expect("doubling step").legal_basis.as_deref(),
        Some("Art. 183 CPC")
    );
}

#[test]
fn a_substantive_deadline_in_a_labour_court_does_not_change() {
    let substantive = DeadlineRequest {
        kind: DeadlineKind::Substantive,
        unit: LengthUnit::Days,
        ..procedural(TriggerKind::Manual, "2026-12-01", 30)
    };
    let labour = count(&at(TRT2, substantive.clone()), &NationalCalendar);
    let state = count(&at(TJSP, substantive), &NationalCalendar);
    assert_eq!(labour.trail, state.trail);
}
