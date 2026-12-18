use app::support::deadlines::{
    CourtRef, DeadlineKind, DeadlineRequest, LengthUnit, NonWorkingDays, RULE_VERSION, TriggerKind, calculate,
};
use laravel::time::civil::Date;

pub(super) fn d(s: &str) -> Date {
    s.parse().expect("valid test date")
}

pub(super) fn procedural(trigger_kind: TriggerKind, trigger: &str, length: u32) -> DeadlineRequest {
    DeadlineRequest {
        kind: DeadlineKind::Procedural,
        trigger_kind,
        trigger_date: d(trigger),
        length,
        unit: LengthUnit::BusinessDays,
        doubled_reason: None,
        substantive_nature: None,
        court: CourtRef::unknown(),
        soft_offset_days: 2,
        alternate_trigger: None,
    }
}

pub(super) struct Case {
    pub(super) name: &'static str,
    pub(super) basis: &'static str,
    pub(super) request: DeadlineRequest,
    pub(super) fatal: &'static str,
}

pub(super) fn assert_cases(cases: Vec<Case>, calendar: &dyn NonWorkingDays) {
    for case in cases {
        let result = calculate(&case.request, calendar)
            .unwrap_or_else(|e| panic!("{} [{}]: unexpected error {e}", case.name, case.basis));
        assert_eq!(
            result.fatal_date,
            d(case.fatal),
            "{} [{}]\ntrail: {:#?}",
            case.name,
            case.basis,
            result.trail
        );
        assert!(
            result.soft_date <= result.fatal_date,
            "{}: soft date must never be after the fatal date",
            case.name
        );
        assert_eq!(result.rule_version, RULE_VERSION);
    }
}
