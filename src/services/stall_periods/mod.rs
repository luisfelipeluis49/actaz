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
    if !facts.judicial {
        return Vec::new();
    }
    let mut alerts = Vec::new();
    alerts.extend(stalled_year_alert(facts, last_movement, today));
    alerts.extend(abandonment_alert(facts, today));
    if ENFORCEMENT_STATUSES.contains(&facts.status)
        && !regime_notes(facts).contains(&RegimeNote::BeforeLei14195)
        && let Some(dates) = enforcement_dates(facts)
    {
        alerts.extend(suspension_alert(&dates, today));
        alerts.extend(prescription_alert(&dates, today));
    }
    alerts
}

/// Art. 485 II: knowledge phase, active, no movement for 300 / 365 days.
fn stalled_year_alert(facts: &CaseFacts<'_>, last_movement: Option<Date>, today: Date) -> Option<StatutoryAlert> {
    if facts.status != "active" || facts.phase != Some("knowledge") {
        return None;
    }
    let last = last_movement?;
    let one_year = add_years(last, 1)?;
    let days = days_between(last, today);
    let &threshold = STALLED_YEAR_DAYS.iter().rev().find(|&&t| days >= t)?;
    Some(StatutoryAlert {
        kind: KIND_STALLED_YEAR,
        stage: threshold.to_string(),
        reference_on: last,
        days,
        threshold,
        legal_date: one_year,
    })
}

/// Art. 485 III: an act pending on the plaintiff client for 20 / 30 days.
/// TODO(legal): counted from the date the lawyer enters; Art. 485 §1º also requires personal intimation.
fn abandonment_alert(facts: &CaseFacts<'_>, today: Date) -> Option<StatutoryAlert> {
    if facts.status != "active" {
        return None;
    }
    let since = facts.plaintiff_pending_since?;
    let limit = add_days(since, 30)?;
    let days = days_between(since, today);
    let &threshold = ABANDONMENT_DAYS.iter().rev().find(|&&t| days >= t)?;
    Some(StatutoryAlert {
        kind: KIND_ABANDONMENT,
        stage: threshold.to_string(),
        reference_on: since,
        days,
        threshold,
        legal_date: limit,
    })
}

/// CPC Art. 921 and Lei 6.830/1980 Art. 40: the one-year suspension.
fn suspension_alert(dates: &EnforcementDates, today: Date) -> Option<StatutoryAlert> {
    let (stage, fires_on) = if today >= dates.suspension_end {
        (STAGE_SUSPENSION_END, dates.suspension_end)
    } else if today >= dates.suspension_warning {
        (STAGE_SUSPENSION_WARNING, dates.suspension_warning)
    } else {
        return None;
    };
    Some(StatutoryAlert {
        kind: KIND_SUSPENSION,
        stage: stage.to_string(),
        reference_on: dates.milestone,
        days: days_between(dates.milestone, today),
        threshold: days_between(dates.milestone, fires_on),
        legal_date: dates.suspension_end,
    })
}

/// The prescription warning stages, or the stage reached once the prescription date passed.
fn prescription_alert(dates: &EnforcementDates, today: Date) -> Option<StatutoryAlert> {
    let prescription = dates.prescription?;
    let reached = (today >= prescription).then(|| (STAGE_PRESCRIPTION_REACHED.to_string(), prescription));
    let warning = || {
        PRESCRIPTION_WARNING_DAYS.iter().rev().find_map(|&before| {
            let fires_on = add_days(prescription, -before)?;
            (today >= fires_on).then(|| (before.to_string(), fires_on))
        })
    };
    let (stage, fires_on) = reached.or_else(warning)?;
    Some(StatutoryAlert {
        kind: KIND_PRESCRIPTION,
        stage,
        reference_on: dates.milestone,
        days: days_between(dates.milestone, today),
        threshold: days_between(dates.milestone, fires_on),
        legal_date: prescription,
    })
}

#[cfg(test)]
mod tests;
