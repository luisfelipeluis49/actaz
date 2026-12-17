use super::*;
use laravel::time::civil::date;

fn knowledge() -> CaseFacts<'static> {
    CaseFacts {
        status: "active",
        judicial: true,
        phase: Some("knowledge"),
        enforcement_kind: None,
        opened_on: Some(date(2024, 1, 10)),
        unsuccessful_attempt_known_on: None,
        prescription_years: None,
        plaintiff_pending_since: None,
    }
}

fn enforcement(kind: &'static str, milestone: Date, years: Option<i32>) -> CaseFacts<'static> {
    CaseFacts {
        phase: Some("enforcement"),
        enforcement_kind: Some(kind),
        unsuccessful_attempt_known_on: Some(milestone),
        prescription_years: years,
        ..knowledge()
    }
}

fn only(alerts: &[StatutoryAlert], kind: &str) -> Option<(String, Date)> {
    alerts
        .iter()
        .find(|a| a.kind == kind)
        .map(|a| (a.stage.clone(), a.legal_date))
}

// --- Código Civil Art. 132 §3º --------------------------------------------------------------------------------

#[test]
fn years_end_on_the_same_day_number_or_the_next_day_when_it_is_missing() {
    // CC Art. 132 §3º: "expiram no dia de igual número do de início, ou no imediato, se faltar exata correspondência".
    assert_eq!(add_years(date(2027, 3, 8), 1), Some(date(2028, 3, 8)));
    assert_eq!(add_years(date(2028, 2, 29), 1), Some(date(2029, 3, 1)));
    assert_eq!(add_years(date(2028, 2, 29), 4), Some(date(2032, 2, 29)));
}

// --- CPC Art. 485 II --------------------------------------------------------------------------------------------

#[test]
fn art_485_ii_alerts_at_300_and_365_days_without_movement_in_the_knowledge_phase() {
    let last = date(2025, 6, 1);
    let at = |d: i64| add_days(last, d).unwrap();

    assert_eq!(
        only(&statutory_alerts(&knowledge(), Some(last), at(299)), KIND_STALLED_YEAR),
        None
    );
    assert_eq!(
        only(&statutory_alerts(&knowledge(), Some(last), at(300)), KIND_STALLED_YEAR),
        Some(("300".into(), date(2026, 6, 1)))
    );
    assert_eq!(
        only(&statutory_alerts(&knowledge(), Some(last), at(364)), KIND_STALLED_YEAR).map(|a| a.0),
        Some("300".into())
    );
    assert_eq!(
        only(&statutory_alerts(&knowledge(), Some(last), at(365)), KIND_STALLED_YEAR).map(|a| a.0),
        Some("365".into())
    );
}

#[test]
fn art_485_ii_needs_an_active_judicial_case_in_the_knowledge_phase() {
    let last = date(2025, 1, 1);
    let today = date(2026, 6, 1);
    for facts in [
        CaseFacts {
            phase: None,
            ..knowledge()
        },
        CaseFacts {
            phase: Some("appeal"),
            ..knowledge()
        },
        CaseFacts {
            status: "suspended",
            ..knowledge()
        },
        CaseFacts {
            judicial: false,
            ..knowledge()
        },
    ] {
        assert!(statutory_alerts(&facts, Some(last), today).is_empty(), "{facts:?}");
    }
}

// --- CPC Art. 485 III -------------------------------------------------------------------------------------------

#[test]
fn art_485_iii_alerts_at_20_and_30_days_of_a_pending_plaintiff_act() {
    let facts = CaseFacts {
        plaintiff_pending_since: Some(date(2026, 5, 1)),
        ..knowledge()
    };
    let movement = Some(date(2026, 5, 30));

    assert_eq!(
        only(&statutory_alerts(&facts, movement, date(2026, 5, 20)), KIND_ABANDONMENT),
        None
    );
    assert_eq!(
        only(&statutory_alerts(&facts, movement, date(2026, 5, 21)), KIND_ABANDONMENT),
        Some(("20".into(), date(2026, 5, 31)))
    );
    assert_eq!(
        only(&statutory_alerts(&facts, movement, date(2026, 5, 31)), KIND_ABANDONMENT).map(|a| a.0),
        Some("30".into())
    );
}

// --- CPC Art. 921 and Lei 6.830/1980 Art. 40 --------------------------------------------------------------------

#[test]
fn the_issue_example_milestone_08_03_2027() {
    // #106: milestone Mon 08/03/2027 → end of the suspension Wed 08/03/2028 → prescription 08/03/2033 (N = 5).
    let facts = enforcement(ENFORCEMENT_TAX, date(2027, 3, 8), None);
    let dates = enforcement_dates(&facts).unwrap();

    assert_eq!(dates.suspension_end, date(2028, 3, 8));
    assert_eq!(dates.prescription, Some(date(2033, 3, 8)));
    // 330 calendar days after 08/03/2027 is 01/02/2028 (2028 is a leap year). The issue's example says
    // 07/02/2028, which is 30 days before the end; the earlier date is used (TODO(legal) in the docs §9).
    assert_eq!(dates.suspension_warning, date(2028, 2, 1));
}

#[test]
fn suspension_alerts_at_330_days_and_at_one_year() {
    let facts = enforcement(ENFORCEMENT_EXECUTION, date(2027, 3, 8), None);

    assert_eq!(
        only(&statutory_alerts(&facts, None, date(2028, 1, 31)), KIND_SUSPENSION),
        None
    );
    assert_eq!(
        only(&statutory_alerts(&facts, None, date(2028, 2, 1)), KIND_SUSPENSION),
        Some((STAGE_SUSPENSION_WARNING.into(), date(2028, 3, 8)))
    );
    assert_eq!(
        only(&statutory_alerts(&facts, None, date(2028, 3, 7)), KIND_SUSPENSION).map(|a| a.0),
        Some(STAGE_SUSPENSION_WARNING.into())
    );
    assert_eq!(
        only(&statutory_alerts(&facts, None, date(2028, 3, 8)), KIND_SUSPENSION).map(|a| a.0),
        Some(STAGE_SUSPENSION_END.into())
    );
}

#[test]
fn prescription_alerts_at_180_90_and_30_days_before_one_year_plus_n() {
    let facts = enforcement(ENFORCEMENT_SENTENCE, date(2027, 3, 8), Some(3));
    // 08/03/2027 + 1 + 3 years = 08/03/2031.
    let prescription = date(2031, 3, 8);
    let stage = |today: Date| only(&statutory_alerts(&facts, None, today), KIND_PRESCRIPTION).map(|a| a.0);

    assert_eq!(stage(add_days(prescription, -181).unwrap()), None);
    assert_eq!(stage(add_days(prescription, -180).unwrap()), Some("180".into()));
    assert_eq!(stage(add_days(prescription, -90).unwrap()), Some("90".into()));
    assert_eq!(stage(add_days(prescription, -31).unwrap()), Some("90".into()));
    assert_eq!(stage(add_days(prescription, -30).unwrap()), Some("30".into()));
    assert_eq!(stage(prescription), Some(STAGE_PRESCRIPTION_REACHED.into()));
}

#[test]
fn tax_enforcement_defaults_to_five_years_and_others_need_n() {
    let mut tax = enforcement(ENFORCEMENT_TAX, date(2027, 3, 8), None);
    tax.opened_on = None;
    // Lei 14.195/2021 does not reach Lei 6.830/1980 Art. 40, so a tax case without a start date gets no note.
    assert!(regime_notes(&tax).is_empty());
    let execution = enforcement(ENFORCEMENT_EXECUTION, date(2027, 3, 8), None);

    assert_eq!(enforcement_dates(&tax).unwrap().prescription_years, Some(5));
    assert_eq!(enforcement_dates(&execution).unwrap().prescription, None);
    assert!(regime_notes(&execution).contains(&RegimeNote::PrescriptionYearsMissing));
    assert_eq!(
        only(&statutory_alerts(&execution, None, date(2033, 3, 8)), KIND_PRESCRIPTION),
        None
    );
}

#[test]
fn enforcement_alerts_keep_running_while_the_case_is_suspended_or_archived() {
    for status in ["active", "suspended", "archived"] {
        let facts = CaseFacts {
            status,
            ..enforcement(ENFORCEMENT_TAX, date(2027, 3, 8), None)
        };
        assert!(
            only(&statutory_alerts(&facts, None, date(2028, 3, 8)), KIND_SUSPENSION).is_some(),
            "{status}"
        );
    }
    let closed = CaseFacts {
        status: "closed",
        ..enforcement(ENFORCEMENT_TAX, date(2027, 3, 8), None)
    };
    assert!(statutory_alerts(&closed, None, date(2028, 3, 8)).is_empty());
}

#[test]
fn art_921_cases_started_before_lei_14195_get_a_warning_instead_of_alerts() {
    let mut facts = enforcement(ENFORCEMENT_EXECUTION, date(2027, 3, 8), Some(5));
    facts.opened_on = Some(date(2021, 8, 26));

    assert_eq!(regime_notes(&facts), vec![RegimeNote::BeforeLei14195]);
    assert!(statutory_alerts(&facts, None, date(2028, 3, 8)).is_empty());

    // Published (and effective) on 27/08/2021.
    facts.opened_on = Some(date(2021, 8, 27));
    assert!(regime_notes(&facts).is_empty());
    assert!(!statutory_alerts(&facts, None, date(2028, 3, 8)).is_empty());
}

#[test]
fn tax_enforcement_is_not_affected_by_lei_14195() {
    // Lei 14.195/2021 amended CPC Art. 921 only; Lei 6.830/1980 Art. 40 kept its wording.
    let mut facts = enforcement(ENFORCEMENT_TAX, date(2027, 3, 8), None);
    facts.opened_on = Some(date(2019, 5, 2));

    assert!(regime_notes(&facts).is_empty());
    assert!(!statutory_alerts(&facts, None, date(2028, 3, 8)).is_empty());
}

#[test]
fn a_missing_start_date_still_alerts_but_asks_for_it() {
    let mut facts = enforcement(ENFORCEMENT_EXECUTION, date(2027, 3, 8), Some(5));
    facts.opened_on = None;

    assert_eq!(regime_notes(&facts), vec![RegimeNote::OpenedOnMissing]);
    assert!(!statutory_alerts(&facts, None, date(2028, 3, 8)).is_empty());
}

#[test]
fn no_milestone_no_enforcement_alerts() {
    let mut facts = enforcement(ENFORCEMENT_TAX, date(2027, 3, 8), None);
    facts.unsuccessful_attempt_known_on = None;
    assert!(statutory_alerts(&facts, None, date(2035, 1, 1)).is_empty());
}
