//! How the deadline of a communication is counted: the court whose calendar rules, the term, the kind of count and the
//! title. What becomes of the communication is in [`outcomes`](super::outcomes).

use crate::models::case_court::{CourtDirectory, is_at_a_superior_court};
use crate::models::domicilio::{DomicilioCommunication, TYPE_CITATION};
use crate::models::{LegalCase, Publication};
use crate::support::deadlines::{AlternateTrigger, CourtRef, DeadlineKind, DeadlineRequest, LengthUnit, TriggerKind};

/// CPC Art. 218 §3º: "Inexistindo preceito legal ou prazo determinado pelo juiz, será de 5 (cinco) dias o prazo para
/// a prática de ato processual a cargo da parte." Used when the court sent no term in days: the shortest general
/// term, so the earliest fatal date, until a lawyer reads the act.
pub const DEFAULT_LENGTH_BUSINESS_DAYS: u32 = 5;
/// The same in a criminal case, where CPC Art. 218 is not the rule: the shortest term of the CPP, the embargos de
/// declaração (Arts. 382 and 619), in calendar days (#519).
pub const DEFAULT_LENGTH_CRIMINAL_DAYS: u32 = 2;
/// Internal target, in business days before the fatal date.
pub const SOFT_OFFSET_DAYS: u32 = 2;

/// The court of a communication (#519): the superior court it names, else its own `J.TR` (from the CNJ number), else the
/// one of the linked case. The comarca of the case counts only for an act of that comarca (`place_of_act`): the city
/// holidays of another place would make the date late. Refused when only an unreadable number could tell the court (#519).
pub async fn court_of(
    communication: &DomicilioCommunication,
    legal_case: Option<&LegalCase>,
) -> laravel::Result<CourtRef> {
    let courts = CourtDirectory::load().await?;
    let (own, named) = (communication.court_ref.as_deref(), communication.court_name.as_deref());
    if let (None, Some(legal_case)) = (courts.court_of_act(own, named), legal_case) {
        courts.place_to_count(legal_case)?;
    }
    Ok(likely_court(&courts, communication, legal_case))
}

/// The same court for the time zone of a ciência, which is never refused: a court that nobody knows has the zone of
/// Brasília, as in `deadline_workflow::court_time_zone`.
pub(super) async fn court_for_zone(
    communication: &DomicilioCommunication,
    legal_case: Option<&LegalCase>,
) -> laravel::Result<CourtRef> {
    Ok(likely_court(&CourtDirectory::load().await?, communication, legal_case))
}

fn likely_court(
    courts: &CourtDirectory,
    communication: &DomicilioCommunication,
    legal_case: Option<&LegalCase>,
) -> CourtRef {
    let (own, named) = (communication.court_ref.as_deref(), communication.court_name.as_deref());
    let of_act = courts.court_of_act(own, named);
    let Some(legal_case) = legal_case else {
        return of_act.unwrap_or_default();
    };
    let case = courts.place_of(legal_case).court;
    let moved_up = named.is_none() && (case.is_higher_court() || is_at_a_superior_court(legal_case));
    match of_act {
        Some(_) if moved_up => case,
        Some(court) if court.unit.is_some() || !court.same_tribunal(&case) => court,
        _ => courts.place_of_act(&case, communication.court_unit.as_deref()),
    }
}

pub async fn linked_case(communication: &DomicilioCommunication) -> laravel::Result<Option<LegalCase>> {
    let Some(case_id) = communication.legal_case_id else {
        return Ok(None);
    };
    LegalCase::query()
        .filter(LegalCase::id.eq(case_id) & LegalCase::firm_id.eq(communication.firm_id))
        .first()
        .await
}

/// `prazo` when the court sent it in days, else the default of the procedure (marked provisional).
/// TODO(legal): a term the court sent in hours, months or years, or none at all, gets the shortest general term until a
/// lawyer reads the act: the earliest date, never a later one.
pub(super) fn length_of(communication: &DomicilioCommunication, criminal: bool) -> (u32, bool) {
    let default = if criminal {
        DEFAULT_LENGTH_CRIMINAL_DAYS
    } else {
        DEFAULT_LENGTH_BUSINESS_DAYS
    };
    match (communication.term_unit.as_deref(), communication.term_length) {
        (Some("DIAS"), Some(days)) if days > 0 => (u32::try_from(days).unwrap_or(default), false),
        _ => (default, true),
    }
}

/// The procedural-deadline request; paired with a DJEN publication it counts from the availability date and the
/// portal date becomes the alternate trigger. A criminal case counts calendar days (CPP Art. 798, #519); nobody answered
/// about Art. 798-A yet, so the date is the earlier one, with a warning.
pub(super) fn deadline_request(
    criminal: bool,
    court: CourtRef,
    portal: AlternateTrigger,
    length: u32,
    publication: Option<&Publication>,
) -> DeadlineRequest {
    let (kind, unit) = if criminal {
        (DeadlineKind::Criminal, LengthUnit::Days)
    } else {
        (DeadlineKind::Procedural, LengthUnit::BusinessDays)
    };
    let portal = portal.for_kind(kind);
    let (trigger_kind, trigger_date, alternate_trigger) = match publication {
        Some(publication) => (TriggerKind::Availability, publication.availability_date, Some(portal)),
        None => (portal.kind, portal.date, None),
    };
    DeadlineRequest {
        kind,
        trigger_kind,
        trigger_date,
        length,
        unit,
        // Doubling is always the lawyer's choice (Arts. 180, 183, 186, 229 CPC); without it the date is earlier.
        doubled_reason: None,
        substantive_nature: None,
        court,
        soft_offset_days: SOFT_OFFSET_DAYS,
        alternate_trigger,
        recess: None,
    }
}

/// No client or case text: a deadline title is shown wherever the deadline is.
pub(super) fn title_of(communication: &DomicilioCommunication, provisional: Option<u32>) -> String {
    let act = if communication.communication_type == TYPE_CITATION {
        "Resposta à citação"
    } else {
        "Prazo da intimação"
    };
    if let Some(days) = provisional {
        format!("{act} (Domicílio Judicial Eletrônico) — prazo provisório de {days} dias, conferir o teor")
    } else {
        format!("{act} (Domicílio Judicial Eletrônico)")
    }
}
