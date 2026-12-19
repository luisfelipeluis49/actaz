//! Which deadline (if any) a Domicílio communication gives: #81 round 2, J4 and J5. Pure: no I/O, no clock. The
//! caller supplies "today" in the court's zone and the court calendar (#25), and creates the deadline through
//! `models::deadline` (the engine computes every date; AGENTS.md rule 5).
//!
//! | Situation | Result | Source |
//! | --- | --- | --- |
//! | Citation, ciência taken (opened in ActaZ or in the portal) | `electronic_citation_confirmed` on the ciência date | CPC Art. 231 IX; Res. CNJ 455/2022 Art. 20 §3º-B; J5 item 1 |
//! | Citation to a private company, not confirmed in 3 business days from sending | no deadline; critical alert; suggested internal task due 2 business days later | CPC Art. 246 §§1º-A to 1º-C; Res. 455 Art. 20 §3º; J4 |
//! | Citation to a public-law entity, not opened in 10 calendar days | `tacit_electronic` from the sending date | Res. 455 Art. 20 §3º-A; J5 item 3 |
//! | Intimation (or any other personal communication), ciência taken | `intimation` on the ciência date | Res. 455 Art. 20 caput, §1º; Lei 11.419/2006 Art. 5º §§1º-2º; J5 item 4 |
//! | Intimation, not opened in 10 calendar days | `tacit_electronic` from the sending date | Res. 455 Art. 20 §4º; Lei 11.419 Art. 5º §3º; J5 item 5 |
//! | Cancelled by the court | nothing | Domicílio status `CANCELADA` |

use laravel::time::ToSpan;
use laravel::time::civil::Date;

use crate::models::domicilio::{STATUS_AUTOMATIC, STATUS_CANCELLED, TYPE_CITATION};
use crate::support::deadlines::{CourtRef, NonWorkingDays, TriggerKind};

/// "não havendo aperfeiçoamento em até 3 (três) dias úteis, contados da data do envio" (Res. 455 Art. 20 §3º;
/// CPC Art. 246 §1º-A).
pub const CITATION_CONFIRMATION_BUSINESS_DAYS: u32 = 3;
/// Res. 455 Art. 20 §§3º-A and 4º; Lei 11.419/2006 Art. 5º §3º.
pub const TACIT_CALENDAR_DAYS: i64 = 10;
/// J4: "sugerir criação de tarefa interna (não prazo judicial) com meta de 2 dias úteis".
pub const JUSTIFICATION_TASK_BUSINESS_DAYS: u32 = 2;
/// J4's task title, as decided.
pub const JUSTIFICATION_TASK_TITLE: &str =
    "Documentar justa causa para a não confirmação da citação eletrônica (art. 246, § 1º-B, CPC)";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Facts {
    pub communication_type: String,
    /// The client is a pessoa jurídica de direito público.
    pub public_law: bool,
    pub portal_status: String,
    pub sent_on: Date,
    /// `dataFinalCiencia`, when the court sent it.
    pub ciencia_due_on: Option<Date>,
    /// Ciência actually taken: the court-local date of an opening in ActaZ, or the portal's `dataCiente` when the
    /// company opened it elsewhere. `None` for tacit ciência.
    pub aware_on: Option<Date>,
    /// Today in the court's zone.
    pub today: Date,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    /// Nothing to do yet: the ciência period is still running.
    Wait,
    Cancelled,
    /// Create a deadline with this engine trigger.
    Deadline {
        trigger: TriggerKind,
        date: Date,
    },
    /// J4: no deadline. `alert_on` is the first day after the confirmation period; the task is due
    /// [`JUSTIFICATION_TASK_BUSINESS_DAYS`] business days after it.
    CitationNotConfirmed {
        alert_on: Date,
        task_due_on: Date,
    },
}

pub fn decide(facts: &Facts, calendar: &dyn NonWorkingDays, court: &CourtRef) -> Decision {
    if facts.portal_status == STATUS_CANCELLED {
        return Decision::Cancelled;
    }
    let citation = facts.communication_type == TYPE_CITATION;
    let tacit_by_portal = facts.portal_status == STATUS_AUTOMATIC;
    if let Some(aware_on) = facts.aware_on.filter(|_| !tacit_by_portal) {
        let trigger = if citation {
            TriggerKind::ElectronicCitationConfirmed
        } else {
            TriggerKind::Intimation
        };
        return Decision::Deadline {
            trigger,
            date: aware_on,
        };
    }
    if citation && !facts.public_law {
        return decide_citation(facts, calendar, court);
    }
    let tacit_on = facts
        .sent_on
        .checked_add(TACIT_CALENDAR_DAYS.days())
        .unwrap_or(facts.sent_on);
    if tacit_by_portal || facts.today > tacit_on {
        return Decision::Deadline {
            trigger: TriggerKind::TacitElectronic,
            date: facts.sent_on,
        };
    }
    Decision::Wait
}

/// J4: a private-law citation waits out its confirmation window, then asks for a justification task.
fn decide_citation(facts: &Facts, calendar: &dyn NonWorkingDays, court: &CourtRef) -> Decision {
    let mut window_end = add_business_days(calendar, court, facts.sent_on, CITATION_CONFIRMATION_BUSINESS_DAYS);
    // The court's own "data final para ciência", when earlier, ends the window (earlier alert).
    if let Some(due) = facts.ciencia_due_on {
        window_end = window_end.min(due);
    }
    if facts.today <= window_end {
        return Decision::Wait;
    }
    let alert_on = window_end.checked_add(1.day()).unwrap_or(window_end);
    let task_due_on = add_business_days(calendar, court, alert_on, JUSTIFICATION_TASK_BUSINESS_DAYS);
    Decision::CitationNotConfirmed { alert_on, task_due_on }
}

/// `n` business days after `from` (`from` excluded, as Art. 224 excludes the start day), skipping weekends,
/// holidays and days without court business of the court calendar. Court-suspension and recess days count, as in
/// the engine's Art. 231 IX rule (#81 I5): the earlier reading.
/// TODO(legal): whether recess days (CPC Art. 220) count among the 3 days of CPC Art. 246 §1º-A. Counting them gives
/// the earlier end of the window, hence the earlier alert.
pub fn add_business_days(calendar: &dyn NonWorkingDays, court: &CourtRef, from: Date, n: u32) -> Date {
    let mut day = from;
    let mut counted = 0;
    let mut guard = 0;
    while counted < n && guard < 400 {
        guard += 1;
        let Ok(next) = day.checked_add(1.day()) else {
            break;
        };
        day = next;
        let excluded = calendar
            .non_working_reason(court, day)
            .is_some_and(|reason| reason.kind.excludes_day());
        if !excluded {
            counted += 1;
        }
    }
    day
}

#[cfg(test)]
mod tests {
    use laravel::time::civil::date;

    use super::*;
    use crate::models::domicilio::{STATUS_AWARE, STATUS_IN_PROGRESS, TYPE_INTIMATION};
    use crate::support::deadlines::{FixtureCalendar, NonWorkingKind};

    fn tjsp() -> CourtRef {
        CourtRef::parse("8.26").expect("court")
    }

    /// Fixed national days plus the TJSP's Holy Week (25 and 26/03/2027), as seeded: Good Friday is movable, so it
    /// comes from the court calendar, not from the code.
    fn calendar() -> FixtureCalendar {
        FixtureCalendar::national()
            .with(date(2027, 3, 25), NonWorkingKind::CourtHoliday, "Quinta-feira Santa")
            .with(date(2027, 3, 26), NonWorkingKind::CourtHoliday, "Sexta-feira da Paixão")
    }

    fn facts(communication_type: &str, public_law: bool, today: Date) -> Facts {
        Facts {
            communication_type: communication_type.to_string(),
            public_law,
            portal_status: STATUS_IN_PROGRESS.to_string(),
            sent_on: date(2027, 3, 8),
            ciencia_due_on: None,
            aware_on: None,
            today,
        }
    }

    #[test]
    fn j4_a_private_companys_citation_alerts_after_three_business_days() {
        // Gemini's J4 example: sent Mon 08/03/2027; Tue 09 (1), Wed 10 (2), Thu 11/03 (3). Still waiting on 11/03.
        let calendar = calendar();
        let waiting = decide(&facts(TYPE_CITATION, false, date(2027, 3, 11)), &calendar, &tjsp());
        assert_eq!(waiting, Decision::Wait);

        // Fri 12/03/2027: no deadline, alert; task due Mon 15 (1), Tue 16/03/2027 (2).
        let decided = decide(&facts(TYPE_CITATION, false, date(2027, 3, 12)), &calendar, &tjsp());
        assert_eq!(
            decided,
            Decision::CitationNotConfirmed {
                alert_on: date(2027, 3, 12),
                task_due_on: date(2027, 3, 16),
            }
        );
    }

    #[test]
    fn j4_the_window_skips_court_holidays() {
        // Sent Tue 23/03/2027: Wed 24 (1), Thu 25 TJSP holiday, Fri 26 Good Friday, Mon 29 (2), Tue 30/03 (3).
        let mut f = facts(TYPE_CITATION, false, date(2027, 3, 30));
        f.sent_on = date(2027, 3, 23);
        assert_eq!(decide(&f, &calendar(), &tjsp()), Decision::Wait);
        f.today = date(2027, 3, 31);
        // Alert Wed 31/03; task Thu 01/04 (1), Fri 02/04/2027 (2).
        assert_eq!(
            decide(&f, &calendar(), &tjsp()),
            Decision::CitationNotConfirmed {
                alert_on: date(2027, 3, 31),
                task_due_on: date(2027, 4, 2),
            }
        );
    }

    #[test]
    fn j4_an_earlier_data_final_para_ciencia_ends_the_window() {
        let mut f = facts(TYPE_CITATION, false, date(2027, 3, 11));
        f.ciencia_due_on = Some(date(2027, 3, 10));
        assert!(matches!(
            decide(&f, &calendar(), &tjsp()),
            Decision::CitationNotConfirmed { alert_on, .. } if alert_on == date(2027, 3, 11)
        ));
    }

    #[test]
    fn j5_confirmed_citations_and_intimations_use_the_ciencia_date() {
        let mut citation = facts(TYPE_CITATION, false, date(2027, 3, 9));
        citation.aware_on = Some(date(2027, 3, 8));
        citation.portal_status = STATUS_AWARE.to_string();
        assert_eq!(
            decide(&citation, &calendar(), &tjsp()),
            Decision::Deadline {
                trigger: TriggerKind::ElectronicCitationConfirmed,
                date: date(2027, 3, 8)
            }
        );

        let mut intimation = facts(TYPE_INTIMATION, false, date(2027, 3, 9));
        intimation.aware_on = Some(date(2027, 3, 8));
        assert_eq!(
            decide(&intimation, &calendar(), &tjsp()),
            Decision::Deadline {
                trigger: TriggerKind::Intimation,
                date: date(2027, 3, 8)
            }
        );
    }

    #[test]
    fn j5_tacit_after_ten_calendar_days_for_intimations_and_public_citations() {
        // Sent 08/03/2027 + 10 calendar days = Thu 18/03: deemed received at the end of that day.
        for (kind, public_law) in [(TYPE_INTIMATION, false), (TYPE_CITATION, true)] {
            assert_eq!(
                decide(&facts(kind, public_law, date(2027, 3, 18)), &calendar(), &tjsp()),
                Decision::Wait
            );
            assert_eq!(
                decide(&facts(kind, public_law, date(2027, 3, 19)), &calendar(), &tjsp()),
                Decision::Deadline {
                    trigger: TriggerKind::TacitElectronic,
                    date: date(2027, 3, 8)
                }
            );
        }

        // The portal already says "ciência automática": no need to wait.
        let mut f = facts(TYPE_INTIMATION, false, date(2027, 3, 10));
        f.portal_status = STATUS_AUTOMATIC.to_string();
        f.aware_on = Some(date(2027, 3, 18));
        assert!(matches!(
            decide(&f, &calendar(), &tjsp()),
            Decision::Deadline {
                trigger: TriggerKind::TacitElectronic,
                ..
            }
        ));
    }

    #[test]
    fn cancelled_communications_give_nothing() {
        let mut f = facts(TYPE_CITATION, false, date(2027, 4, 30));
        f.portal_status = STATUS_CANCELLED.to_string();
        assert_eq!(decide(&f, &calendar(), &tjsp()), Decision::Cancelled);
    }
}
