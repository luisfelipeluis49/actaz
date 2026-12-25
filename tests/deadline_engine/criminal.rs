//! Criminal procedural deadlines (#519): CPP arts. 798 and 798-A, Lei 11.419/2006 arts. 4º, 5º and 10, Lei 1.408/1951
//! art. 3º. Every date was counted by hand on a printed calendar. Rules: docs/domain/deadlines.md §2d.

use super::support::{Case, assert_cases};
use crate::common::dates::d;
use app::support::deadlines::{
    AlternateTrigger, Calculation, CourtRef, DeadlineError, DeadlineKind, DeadlineRequest, DoubledReason,
    FixtureCalendar, LengthUnit, NationalCalendar, NonWorkingKind, RecessRule, StepKind, TriggerKind, calculate,
};

fn criminal(trigger_kind: TriggerKind, trigger: &str, length: u32) -> DeadlineRequest {
    DeadlineRequest {
        kind: DeadlineKind::Criminal,
        trigger_kind,
        trigger_date: d(trigger),
        length,
        unit: LengthUnit::Days,
        doubled_reason: None,
        substantive_nature: None,
        court: CourtRef::unknown(),
        soft_offset_days: 2,
        alternate_trigger: None,
        recess: None,
    }
}

fn published(on: &str, length: u32) -> DeadlineRequest {
    criminal(TriggerKind::Publication, on, length)
}

fn answered(recess: RecessRule, request: DeadlineRequest) -> DeadlineRequest {
    DeadlineRequest {
        recess: Some(recess),
        ..request
    }
}

fn case(name: &'static str, basis: &'static str, request: DeadlineRequest, fatal: &'static str) -> Case {
    Case {
        name,
        basis,
        request,
        fatal,
    }
}

fn count(request: &DeadlineRequest) -> Calculation {
    calculate(request, &NationalCalendar).expect("calculation")
}

#[test]
fn every_calendar_day_counts_from_the_first_working_day_after_the_notice() {
    assert_cases(
        vec![
            // The two dates of #519. Mon 01/02/2027 out; 02/02 (1) … 11/02 (10), Thursday. Civil count: 17/02.
            case("ten days", "798 §1º", published("2027-02-01", 10), "2027-02-11"),
            // Mon 01/03/2027 out; 02/03 (1) … 11/03 (10), Thursday. Civil count: 15/03.
            case(
                "ten days in March",
                "798 §1º",
                published("2027-03-01", 10),
                "2027-03-11",
            ),
            case("one day", "798 §1º", published("2027-03-01", 1), "2027-03-02"),
            // Thu 04/02/2027 out; 05/02 (1) … 14/02 (10) is a Sunday: Mon 15/02.
            case("end on Sunday", "798 §3º", published("2027-02-04", 10), "2027-02-15"),
            // Fri 05/03/2027: Saturday and Sunday can't be the first day. Mon 08/03 (1) … Fri 12/03 (5).
            case(
                "notice on a Friday",
                "Lei 11.419 4º §4º",
                published("2027-03-05", 5),
                "2027-03-12",
            ),
            case(
                "one day from a Friday",
                "Lei 11.419 4º §4º",
                published("2027-03-05", 1),
                "2027-03-08",
            ),
        ],
        &NationalCalendar,
    );
}

#[test]
fn carnival_inside_the_period_counts_and_at_its_end_postpones() {
    // Easter is 28/03/2027, so Carnival is Mon 08 and Tue 09/02: holidays of the Justiça Federal (Lei 5.010, 62 III).
    let federal = |length| DeadlineRequest {
        court: CourtRef::new(4, 3),
        ..published("2027-02-01", length)
    };
    assert_cases(
        vec![
            case("Carnival inside", "798 caput", federal(10), "2027-02-11"),
            // 02/02 (1) … 08/02 (7), 09/02 (8): Wed 10/02.
            case("end on the Monday", "798 §3º", federal(7), "2027-02-10"),
            case("end on the Tuesday", "798 §3º", federal(8), "2027-02-10"),
        ],
        &NationalCalendar,
    );
}

#[test]
fn the_gazette_and_the_portal_give_the_notice_day() {
    assert_cases(
        vec![
            // DJEN Fri 05/03/2027: published Mon 08/03; 09/03 (1) … 13/03 (5) is a Saturday: Mon 15/03.
            case(
                "DJEN on a Friday",
                "Lei 11.419 4º §§3º-4º",
                criminal(TriggerKind::Availability, "2027-03-05", 5),
                "2027-03-15",
            ),
            // Read on Sat 06/02/2027: Mon 08/02 is the notice; 09/02 (1) … 13/02 (5), Saturday: Mon 15/02.
            case(
                "read on a Saturday",
                "Lei 11.419 5º §2º",
                criminal(TriggerKind::Intimation, "2027-02-06", 5),
                "2027-02-15",
            ),
            // Sent Mon 01/02/2027, tacit on Thu 11/02; 12/02 (1) … Tue 16/02 (5).
            case(
                "tacit",
                "Lei 11.419 5º §3º",
                criminal(TriggerKind::TacitElectronic, "2027-02-01", 5),
                "2027-02-16",
            ),
        ],
        &NationalCalendar,
    );
}

/// A citation confirmed in a portal is the notice itself. Sat 06/03/2027, five days: the count starts on Mon 08/03, so 08 to
/// Fri 12/03. The gazette of Fri 05/03 gives Mon 15/03, and the earlier date wins. Civil deadlines have no such second date.
#[test]
fn the_day_of_a_notice_counts_next_to_the_gazette() {
    let notice = AlternateTrigger {
        kind: TriggerKind::Manual,
        date: d("2027-03-06"),
    };
    let both = DeadlineRequest {
        alternate_trigger: Some(notice),
        ..criminal(TriggerKind::Availability, "2027-03-05", 5)
    };
    assert_eq!(count(&both).fatal_date, d("2027-03-12"));
    let civil = DeadlineRequest {
        kind: DeadlineKind::Procedural,
        unit: LengthUnit::BusinessDays,
        ..both
    };
    assert_eq!(
        calculate(&civil, &NationalCalendar),
        Err(DeadlineError::InvalidAlternateTrigger)
    );
}

/// DJEN Mon 14/12/2026, 10 days: published Tue 15/12; 16 (1), 17, 18, 19 (4).
/// - Suspended: 21/01 (5), 22, 23, 24, 25, 26/01 (10), a Tuesday.
/// - Running: 20 (5) … 25/12 (10), Christmas, a Friday; Mon 28/12.
fn year_end() -> DeadlineRequest {
    criminal(TriggerKind::Availability, "2026-12-14", 10)
}

#[test]
fn the_year_end_suspends_unless_an_exception_applies() {
    let suspended = count(&answered(RecessRule::Suspended, year_end()));
    assert_eq!(suspended.fatal_date, d("2027-01-26"));
    let pause: Vec<_> = suspended
        .trail
        .iter()
        .filter(|s| s.kind == StepKind::Suspended)
        .collect();
    assert_eq!(pause.len(), 1);
    assert_eq!(pause[0].date, d("2026-12-20"));
    assert_eq!(pause[0].legal_basis.as_deref(), Some("Art. 798-A, caput, CPP"));

    for (rule, article) in [
        (RecessRule::Custody, "Art. 798-A, I, CPP"),
        (RecessRule::MariaDaPenha, "Art. 798-A, II, CPP"),
        (RecessRule::Urgent, "Art. 798-A, III, CPP"),
    ] {
        let running = count(&answered(rule, year_end()));
        assert_eq!(running.fatal_date, d("2026-12-28"), "{rule:?}");
        assert!(running.trail.iter().any(|s| s.legal_basis.as_deref() == Some(article)));
        assert_eq!(
            running.has_warning("criminal_urgent_needs_order"),
            rule == RecessRule::Urgent
        );
    }
}

#[test]
fn without_an_answer_the_earlier_date_rules_and_the_other_is_shown() {
    let result = count(&year_end());
    assert_eq!(result.fatal_date, d("2026-12-28"));
    let warning = result.warnings.iter().find(|w| w.code == "criminal_recess_unanswered");
    assert!(warning.expect("the question").message.contains("26/01/2027"));
    // Away from the year end the answer changes nothing, so nothing is asked.
    assert!(!count(&published("2027-03-01", 10)).has_warning("criminal_recess_unanswered"));
}

#[test]
fn a_count_that_starts_in_the_suspension_waits_for_its_end() {
    // Published Mon 21/12/2026: 21/01/2027 is a Thursday (1); 25/01 (5), Monday.
    let request = answered(RecessRule::Suspended, published("2026-12-21", 5));
    assert_eq!(count(&request).fatal_date, d("2027-01-25"));
    // Published Fri 18/12/2026 with the accused in custody: Mon 21/12 (1) … Fri 25/12 (5), Christmas: Mon 28/12.
    let request = answered(RecessRule::Custody, published("2026-12-18", 5));
    assert_eq!(count(&request).fatal_date, d("2026-12-28"));
}

#[test]
fn a_last_day_just_before_the_suspension_keeps_the_earlier_date() {
    // Mon 14/12/2026 out; 15 (1) … Sat 19/12 (5). The next working day, Mon 21/12, is already in the suspension.
    let result = count(&answered(RecessRule::Suspended, published("2026-12-14", 5)));
    assert_eq!(result.fatal_date, d("2026-12-21"));
    assert!(result.has_warning("criminal_end_meets_suspension"));
    // The recess of the court, 20/12 to 06/01, does not take the end to 07/01: neither one that the calendar of the
    // tribunal has, nor the one of the Justiça Federal (Lei 5.010, 62 I).
    let request = answered(RecessRule::Suspended, published("2026-12-14", 5));
    let recess = FixtureCalendar::national().with_range(
        d("2026-12-20"),
        d("2027-01-06"),
        NonWorkingKind::CourtHoliday,
        "recesso do tribunal",
    );
    let result = calculate(&request, &recess).expect("calculation");
    assert_eq!(result.fatal_date, d("2026-12-21"));
    let federal = DeadlineRequest {
        court: CourtRef::new(4, 3),
        ..request
    };
    assert_eq!(count(&federal).fatal_date, d("2026-12-21"));
}

#[test]
fn a_court_recess_does_not_hold_a_deadline_that_keeps_running() {
    let calendar = FixtureCalendar::national().with_range(
        d("2026-12-20"),
        d("2027-01-06"),
        NonWorkingKind::CourtHoliday,
        "recesso do tribunal",
    );
    // Fri 18/12/2026 out; Mon 21/12 (1) … Wed 30/12 (10).
    let request = answered(RecessRule::Custody, published("2026-12-18", 10));
    let result = calculate(&request, &calendar).expect("calculation");
    assert_eq!(result.fatal_date, d("2026-12-30"));
    assert!(result.has_warning("criminal_end_not_moved"));
}

#[test]
fn court_acts_move_only_what_the_law_moves() {
    let on = |kind| FixtureCalendar::weekends_only().with(d("2027-03-11"), kind, "ato do tribunal");
    let count = |kind| calculate(&published("2027-03-01", 10), &on(kind)).expect("calculation");
    // The last day is Thu 11/03/2027.
    let closed = count(NonWorkingKind::NoForensicBusiness);
    assert_eq!(closed.fatal_date, d("2027-03-12"));
    let outage = count(NonWorkingKind::SystemUnavailable);
    assert_eq!(outage.fatal_date, d("2027-03-12"));
    assert!(
        outage
            .trail
            .iter()
            .any(|s| s.legal_basis.as_deref() == Some("Lei 11.419/2006, Art. 10, § 2º"))
    );
    // Not clear in criminal procedure: the date stays and the person is told.
    let short = count(NonWorkingKind::PartialHours);
    assert_eq!(short.fatal_date, d("2027-03-11"));
    assert!(short.has_warning("criminal_end_not_moved"));
    let suspension = count(NonWorkingKind::DeadlineSuspension);
    assert_eq!(suspension.fatal_date, d("2027-03-11"));
    assert!(suspension.has_warning("criminal_court_suspension"));
}

#[test]
fn only_the_public_defender_has_double_time() {
    let doubled = |reason| DeadlineRequest {
        doubled_reason: Some(reason),
        ..published("2027-02-01", 5)
    };
    // 5 → 10 days: 11/02/2027.
    let defender = count(&doubled(DoubledReason::PublicDefender));
    assert_eq!((defender.fatal_date, defender.effective_length), (d("2027-02-11"), 10));
    let step = defender
        .trail
        .iter()
        .find(|s| s.kind == StepKind::Doubled)
        .expect("a doubling step");
    assert_eq!(
        step.legal_basis.as_deref(),
        Some("LC 80/1994, Arts. 44, I, 89, I, e 128, I")
    );
    for reason in [
        DoubledReason::PublicProsecutor,
        DoubledReason::PublicTreasury,
        DoubledReason::CoPartiesDistinctCounsel,
    ] {
        let refused = calculate(&doubled(reason), &NationalCalendar);
        assert_eq!(refused.unwrap_err(), DeadlineError::CriminalDoubling);
    }
}

#[test]
fn what_criminal_procedure_does_not_have_is_refused() {
    let business_days = DeadlineRequest {
        unit: LengthUnit::BusinessDays,
        ..published("2027-02-01", 10)
    };
    let refused = |request| calculate(&request, &NationalCalendar).unwrap_err();
    assert_eq!(refused(business_days), DeadlineError::CriminalRequiresCalendarDays);
    // Lei 11.419/2006, Art. 6º leaves criminal citations out of the electronic ones.
    let citation = criminal(TriggerKind::ElectronicCitationConfirmed, "2027-02-01", 10);
    assert_eq!(refused(citation), DeadlineError::CriminalElectronicCitation);
    let backward = criminal(TriggerKind::BackwardFromEvent, "2027-02-01", 10);
    assert_eq!(refused(backward), DeadlineError::InvalidBackwardDeadline);
}

#[test]
fn every_step_cites_its_article() {
    let result = count(&answered(RecessRule::Suspended, year_end()));
    let silent = [StepKind::Trigger, StepKind::SoftTarget];
    for step in result.trail.iter().filter(|s| !silent.contains(&s.kind)) {
        assert!(step.legal_basis.is_some(), "{step:?}");
    }
    assert!(
        !result
            .trail
            .iter()
            .any(|s| s.legal_basis.as_deref().is_some_and(|b| b.contains("219")))
    );
}
