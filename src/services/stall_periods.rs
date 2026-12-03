//! Statutory stall periods (#106; #81 round 2, G3): which legal alerts a case should have today.
//!
//! Pure date logic, no database: the daily sweep (`services::stagnation::sweep`) feeds it the case and its last
//! movement and turns the result into `stagnation_alerts` rows. Alerts are reminders only: nothing here, and nothing
//! in the sweep, ever changes the case, its status or its deadlines.
//!
//! Spec and statute quotes: `docs/domain/stagnation-alerts.md` §9.
//!
//! **Calendar days, not business days.** CPC Art. 219 counts only business days "na contagem de prazo em dias,
//! estabelecido por lei ou pelo juiz", and its parágrafo único limits that to "prazos processuais". The periods here
//! are not deadlines for a procedural act: Art. 485 II/III are lapses of inactivity, and the year of suspension
//! plus the prescription of CPC Art. 921 and Lei 6.830/1980 Art. 40 are substantive periods (prescrição). They are
//! counted in calendar days and years, years under Código Civil Art. 132 §3º ("Os prazos de meses e anos expiram no
//! dia de igual número do de início, ou no imediato, se faltar exata correspondência"). Calendar days also give the
//! earlier alert. No court calendar is involved, so the deadline engine is not used.

use laravel::time::ToSpan;
use laravel::time::civil::Date;

/// Execução de título extrajudicial (CPC Arts. 771 ff.).
pub const ENFORCEMENT_EXECUTION: &str = "execution";
/// Cumprimento de sentença (CPC Art. 523). Art. 921 §7º: "Aplica-se o disposto neste artigo ao cumprimento de
/// sentença de que trata o art. 523 deste Código."
pub const ENFORCEMENT_SENTENCE: &str = "sentence_enforcement";
/// Execução fiscal (Lei 6.830/1980).
pub const ENFORCEMENT_TAX: &str = "tax_enforcement";
pub const ENFORCEMENT_KINDS: &[&str] = &[ENFORCEMENT_EXECUTION, ENFORCEMENT_SENTENCE, ENFORCEMENT_TAX];

/// CPC Art. 485 II: "o processo ficar parado durante mais de 1 (um) ano por negligência das partes".
pub const KIND_STALLED_YEAR: &str = "cpc_485_ii";
/// CPC Art. 485 III: "o autor abandonar a causa por mais de 30 (trinta) dias".
pub const KIND_ABANDONMENT: &str = "cpc_485_iii";
/// CPC Art. 921 §1º / Lei 6.830/1980 Art. 40 §2º: the one year of suspension.
pub const KIND_SUSPENSION: &str = "enforcement_suspension";
/// CPC Art. 921 §4º / Lei 6.830/1980 Art. 40 §4º: prescrição intercorrente.
pub const KIND_PRESCRIPTION: &str = "intercurrent_prescription";
pub const STATUTORY_KINDS: &[&str] = &[KIND_STALLED_YEAR, KIND_ABANDONMENT, KIND_SUSPENSION, KIND_PRESCRIPTION];

/// Art. 485 II: days without movement for the "next to" and "over" one year alerts.
pub const STALLED_YEAR_DAYS: [i64; 2] = [300, 365];
/// Art. 485 III: days an act has been pending on the plaintiff.
pub const ABANDONMENT_DAYS: [i64; 2] = [20, 30];
/// Days after the milestone of the first suspension alert.
/// TODO(legal): #106's example puts this alert 30 days before the end of the suspension (07/02/2028 for a milestone
/// on 08/03/2027), which is 336 days in a leap year. The literal 330 days (01/02/2028) is the earlier date and is used.
pub const SUSPENSION_WARNING_DAYS: i64 = 330;
/// Days before the prescription date of the prescription alerts.
pub const PRESCRIPTION_WARNING_DAYS: [i64; 3] = [180, 90, 30];
/// Lei 6.830/1980: the prescription of the tax claim (CTN Art. 174), used when the lawyer gives none.
pub const TAX_PRESCRIPTION_YEARS: i32 = 5;
/// Accepted prescription periods, in years (Código Civil Art. 205 is the longest general one, 10 years; 20 leaves
/// room for special laws).
pub const MIN_PRESCRIPTION_YEARS: i32 = 1;
pub const MAX_PRESCRIPTION_YEARS: i32 = 20;

/// Lei 14.195/2021 gave CPC Art. 921 its current §§ 4º–7º. It was published in the DOU on 27/08/2021 and Art. 58
/// V makes those provisions effective "na data de sua publicação". It has no transitional rule for pending cases.
pub fn lei_14195_effective() -> Date {
    laravel::time::civil::date(2021, 8, 27)
}

pub const STAGE_SUSPENSION_WARNING: &str = "330";
pub const STAGE_SUSPENSION_END: &str = "end";
pub const STAGE_PRESCRIPTION_REACHED: &str = "reached";

/// The case facts the rules read.
#[derive(Clone, Copy, Debug)]
pub struct CaseFacts<'a> {
    pub status: &'a str,
    pub judicial: bool,
    pub phase: Option<&'a str>,
    pub enforcement_kind: Option<&'a str>,
    pub opened_on: Option<Date>,
    pub unsuccessful_attempt_known_on: Option<Date>,
    pub prescription_years: Option<i32>,
    pub plaintiff_pending_since: Option<Date>,
}

/// A statutory alert the case should have today.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatutoryAlert {
    pub kind: &'static str,
    pub stage: String,
    /// The date counted from: last movement (485 II), pending since (485 III) or the milestone (921 / LEF 40).
    pub reference_on: Date,
    /// Calendar days from `reference_on` to today.
    pub days: i64,
    /// Calendar days from `reference_on` to the day this stage fires.
    pub threshold: i64,
    /// The statutory date the alert points at.
    pub legal_date: Date,
}

/// The suspension and prescription dates of an enforcement case (CPC Art. 921; Lei 6.830/1980 Art. 40).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct EnforcementDates {
    pub milestone: Date,
    /// Milestone + 330 days.
    pub suspension_warning: Date,
    /// Milestone + 1 year: end of the suspension (Art. 921 §1º; LEF Art. 40 §2º).
    pub suspension_end: Date,
    /// Milestone + 1 year + N years, when N is known.
    pub prescription: Option<Date>,
    pub prescription_years: Option<i32>,
}

/// Why a case gets a warning instead of (or besides) its statutory alerts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegimeNote {
    /// An Art. 921 case started before Lei 14.195/2021: the regime may differ, so no alerts.
    BeforeLei14195,
    /// An enforcement case without a start date: alerts run (the earlier reading), but the date should be filled in.
    OpenedOnMissing,
    /// No prescription period given (and not a tax enforcement): only the suspension alerts run.
    PrescriptionYearsMissing,
}

/// `date` plus `years` calendar years under Código Civil Art. 132 §3º: the same day number, or the next day when the
/// target month lacks it (29/02 + 1 year = 01/03).
pub fn add_years(date: Date, years: i32) -> Option<Date> {
    let target = date.checked_add(i64::from(years).years()).ok()?;
    if target.day() == date.day() {
        Some(target)
    } else {
        target.checked_add(1.day()).ok()
    }
}

pub fn add_days(date: Date, days: i64) -> Option<Date> {
    date.checked_add(days.days()).ok()
}

/// Whole calendar days from `from` to `to`.
pub fn days_between(from: Date, to: Date) -> i64 {
    crate::services::stagnation::days_between(from, to)
}

/// Whether the case is an enforcement under CPC Art. 921 (not Lei 6.830/1980).
fn is_cpc_921(kind: Option<&str>) -> bool {
    matches!(kind, Some(ENFORCEMENT_EXECUTION | ENFORCEMENT_SENTENCE))
}

/// The prescription period in years: the lawyer's, or 5 for a tax enforcement.
pub fn prescription_years(facts: &CaseFacts<'_>) -> Option<i32> {
    facts
        .prescription_years
        .or_else(|| (facts.enforcement_kind == Some(ENFORCEMENT_TAX)).then_some(TAX_PRESCRIPTION_YEARS))
}

/// The enforcement dates, when the case is an enforcement with a recorded milestone.
pub fn enforcement_dates(facts: &CaseFacts<'_>) -> Option<EnforcementDates> {
    facts.enforcement_kind.filter(|k| ENFORCEMENT_KINDS.contains(k))?;
    let milestone = facts.unsuccessful_attempt_known_on?;
    let years = prescription_years(facts);
    Some(EnforcementDates {
        milestone,
        suspension_warning: add_days(milestone, SUSPENSION_WARNING_DAYS)?,
        suspension_end: add_years(milestone, 1)?,
        prescription: years.and_then(|n| add_years(milestone, 1 + n)),
        prescription_years: years,
    })
}

/// Notes the case page shows next to (or instead of) the alerts.
pub fn regime_notes(facts: &CaseFacts<'_>) -> Vec<RegimeNote> {
    let Some(kind) = facts.enforcement_kind.filter(|k| ENFORCEMENT_KINDS.contains(k)) else {
        return Vec::new();
    };
    let mut notes = Vec::new();
    match facts.opened_on {
        // Lei 14.195/2021 rewrote Art. 921 only; Lei 6.830/1980 Art. 40 was not amended, so tax enforcement keeps
        // its alerts. TODO(legal): the cut-off by filing date (`opened_on`) and pre-2021 tax enforcements.
        Some(opened) if is_cpc_921(Some(kind)) && opened < lei_14195_effective() => {
            notes.push(RegimeNote::BeforeLei14195);
        }
        None if is_cpc_921(Some(kind)) => notes.push(RegimeNote::OpenedOnMissing),
        _ => {}
    }
    if prescription_years(facts).is_none() {
        notes.push(RegimeNote::PrescriptionYearsMissing);
    }
    notes
}

/// Statuses in which the suspension and prescription keep running: the court archives the case after the year of
/// suspension (Art. 921 §2º; LEF Art. 40 §2º) and prescription runs while it is archived. Only `closed` stops them.
const ENFORCEMENT_STATUSES: &[&str] = &["active", "suspended", "archived"];

/// Every statutory alert the case should have on `today`, at its latest reached stage. `last_movement` is the
/// #31 movement date (`services::stagnation::last_movements`).
pub fn statutory_alerts(facts: &CaseFacts<'_>, last_movement: Option<Date>, today: Date) -> Vec<StatutoryAlert> {
    let mut alerts = Vec::new();
    if !facts.judicial {
        return alerts;
    }

    // Art. 485 II: knowledge phase, active, no movement for 300 / 365 days.
    if facts.status == "active"
        && facts.phase == Some("knowledge")
        && let Some(last) = last_movement
        && let Some(one_year) = add_years(last, 1)
    {
        let days = days_between(last, today);
        if let Some(&threshold) = STALLED_YEAR_DAYS.iter().rev().find(|&&t| days >= t) {
            alerts.push(StatutoryAlert {
                kind: KIND_STALLED_YEAR,
                stage: threshold.to_string(),
                reference_on: last,
                days,
                threshold,
                legal_date: one_year,
            });
        }
    }

    // Art. 485 III: an act pending on the plaintiff client for 20 / 30 days.
    // TODO(legal): counted from the date the lawyer enters; Art. 485 §1º also requires personal intimation.
    if facts.status == "active"
        && let Some(since) = facts.plaintiff_pending_since
        && let Some(limit) = add_days(since, 30)
    {
        let days = days_between(since, today);
        if let Some(&threshold) = ABANDONMENT_DAYS.iter().rev().find(|&&t| days >= t) {
            alerts.push(StatutoryAlert {
                kind: KIND_ABANDONMENT,
                stage: threshold.to_string(),
                reference_on: since,
                days,
                threshold,
                legal_date: limit,
            });
        }
    }

    // CPC Art. 921 and Lei 6.830/1980 Art. 40.
    if ENFORCEMENT_STATUSES.contains(&facts.status)
        && !regime_notes(facts).contains(&RegimeNote::BeforeLei14195)
        && let Some(dates) = enforcement_dates(facts)
    {
        let days = days_between(dates.milestone, today);
        let suspension = if today >= dates.suspension_end {
            Some(STAGE_SUSPENSION_END)
        } else if today >= dates.suspension_warning {
            Some(STAGE_SUSPENSION_WARNING)
        } else {
            None
        };
        if let Some(stage) = suspension {
            let fires_on = if stage == STAGE_SUSPENSION_END {
                dates.suspension_end
            } else {
                dates.suspension_warning
            };
            alerts.push(StatutoryAlert {
                kind: KIND_SUSPENSION,
                stage: stage.to_string(),
                reference_on: dates.milestone,
                days,
                threshold: days_between(dates.milestone, fires_on),
                legal_date: dates.suspension_end,
            });
        }

        if let Some(prescription) = dates.prescription {
            let reached = (today >= prescription).then(|| (STAGE_PRESCRIPTION_REACHED.to_string(), prescription));
            let warning = || {
                PRESCRIPTION_WARNING_DAYS.iter().rev().find_map(|&before| {
                    let fires_on = add_days(prescription, -before)?;
                    (today >= fires_on).then(|| (before.to_string(), fires_on))
                })
            };
            if let Some((stage, fires_on)) = reached.or_else(warning) {
                alerts.push(StatutoryAlert {
                    kind: KIND_PRESCRIPTION,
                    stage,
                    reference_on: dates.milestone,
                    days,
                    threshold: days_between(dates.milestone, fires_on),
                    legal_date: prescription,
                });
            }
        }
    }

    alerts
}

#[cfg(test)]
mod tests {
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
}
