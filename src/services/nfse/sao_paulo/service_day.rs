//! The day of the service, which the city reads from the date of the RPS, and the term to turn an RPS into a note
//! (Decreto municipal 53.151/2012, arts. 90 §2, 92 and 134; #459, ADR 0086).

use laravel::time::civil::Date;

use crate::services::nfse::contract::EmissionCheck;
use crate::services::nfse::fixed_iss::form_question;
use crate::services::nfse::national_lines::br_date;
use crate::services::nfse::note_answers::{NoteQuestions, day_of_next_month, days_after};

/// Art. 92: the 10th day after the RPS. The count starts on the next day, and a holiday does not move the end (§ 2).
const TERM_DAYS: i64 = 10;
/// Art. 92, § 1: when the client withholds the ISS, never after this day of the month that follows the service.
const LAST_DAY_WITH_WITHHELD_ISS: i8 = 5;

const NOT_STARTED: &str = "O mês de competência desta fatura ainda não começou, e a prefeitura não aceita RPS com data futura. Emita a nota depois que o serviço for prestado.";
const MISSING_DAY: &str = "Informe na prévia o dia do serviço. O mês de competência desta fatura já terminou, e a prefeitura usa a data do RPS como data do serviço.";

pub(super) fn questions(check: &EmissionCheck<'_>) -> NoteQuestions {
    if !check.start.covers(check.competence_date) {
        return NoteQuestions::default();
    }
    NoteQuestions {
        service_date: check.service_date_question(),
        fixed_iss: form_question(check),
        late_notice: late_notice(check),
    }
}

pub(super) fn issue(check: &EmissionCheck<'_>) -> Option<String> {
    let Some(days) = check.service_date_question() else {
        return Some(NOT_STARTED.to_owned());
    };
    let Some(typed) = check.service_date else {
        return days.required.then(|| MISSING_DAY.to_owned());
    };
    let is_day = typed.parse::<Date>().is_ok_and(|day| day.to_string() == typed);
    if is_day && (days.first.as_str()..=days.last.as_str()).contains(&typed) {
        return None;
    }
    Some(format!(
        "O dia do serviço deve ficar entre {} e {}: dentro do mês de competência da fatura e nunca no futuro.",
        br_date(&days.first),
        br_date(&days.last)
    ))
}

/// The decree fines a late note and does not forbid it, so the person has to know what it can cost. How the web service
/// answers a late day is not known yet.
fn late_notice(check: &EmissionCheck<'_>) -> Option<String> {
    if issue(check).is_some() {
        return None;
    }
    let last_day = last_day_of_term(check.service_day()?, check.withheld.iss_cents > 0)?;
    if check.issue_date <= last_day.as_str() {
        return None;
    }
    let mut text = format!(
        "O prazo para converter este RPS em nota terminou em {} (Decreto municipal 53.151/2012, art. 92). A conversão fora do prazo tem multa{}. Ainda não sabemos se o envio eletrônico da prefeitura aceita uma nota atrasada. Confira com seu contador.",
        br_date(&last_day),
        fine_text(check.fixed_iss)
    );
    if check.settings.environment == "homologacao" {
        text.push_str(" Este envio é só um teste: não cria nota nem multa.");
    }
    Some(text)
}

fn last_day_of_term(service_day: &str, iss_withheld: bool) -> Option<String> {
    let last_day = days_after(service_day, TERM_DAYS)?;
    if !iss_withheld {
        return Some(last_day);
    }
    Some(last_day.min(day_of_next_month(service_day, LAST_DAY_WITH_WITHHELD_ISS)?))
}

/// Art. 134, XII. The fixed amounts change every year (§ 1), so none is on the screen.
// TODO(legal): letter "b" speaks of a month without ISS to collect. ActaZ reads the note of a partnership with a fixed
// ISS as such a case, because none belongs to the note; no official text names it.
fn fine_text(fixed_iss: bool) -> &'static str {
    if fixed_iss {
        " de um valor fixo no mês, porque não há ISS a recolher sobre esta nota (art. 134, XII, \"b\")"
    } else {
        " de 20% do ISS devido, com um valor mínimo por documento que a prefeitura atualiza todo ano (art. 134, XII, \"a\")"
    }
}
