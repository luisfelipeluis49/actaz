//! Whether the kind of count fits the case (#519). A civil count in a criminal case gives a date that is too late, so the
//! warning is in the preview and in every stored calculation, also when a deadline is counted again. It never changes a
//! date.

use crate::models::deadline_acts::{Act, acts_of};
use crate::models::{Deadline, LegalCase};
use crate::support::deadlines::{Calculation, DeadlineKind, DeadlineRequest, TriggerKind, Warning};
use crate::support::plain_text::fold;

const CRIMINAL_CASE: &str = "Este processo é da área penal, e o prazo está contado em dias úteis, pela regra do CPC. O \
                             prazo processual penal corre em dias corridos (Art. 798 CPP): a data certa pode ser \
                             anterior. Confira o tipo de prazo.";
const CRIMINAL_CASE_BACKWARD: &str = "Este processo é da área penal, e o prazo está contado para trás, em dias úteis, \
                                      pela regra do CPC. Confira se ela vale para este ato: no processo penal os \
                                      prazos correm em dias corridos (Art. 798 CPP).";
const CRIMINAL_CASE_SUBSTANTIVE: &str = "Este processo é da área penal. Prazos de direito penal, como a decadência do \
                                         direito de queixa, incluem o dia do começo (Art. 10 CP), e esta contagem o \
                                         exclui: a data certa pode ser anterior.";
/// ActaZ has no area for the ECA, so only the name of an organ tells. TODO(legal): the count itself waits for an answer.
const CHILDHOOD: &str = "O órgão deste processo ou do ato é da infância e juventude, e o prazo está contado em dias \
                         úteis, pela regra do CPC. Nos procedimentos do ECA os prazos correm em dias corridos (Art. \
                         152, § 2º, da Lei 8.069/1990): a data certa pode ser anterior. Confira o tipo de prazo.";
const CHILDHOOD_BACKWARD: &str = "O órgão deste processo ou do ato é da infância e juventude, e o prazo está contado \
                                  para trás, em dias úteis, pela regra do CPC. Confira se ela vale para este ato: nos \
                                  procedimentos do ECA os prazos correm em dias corridos (Art. 152, § 2º, da Lei \
                                  8.069/1990).";
const NO_AREA: &str = "O processo está sem área de atuação, e o prazo está contado em dias úteis, pela regra do CPC. Se \
                       ele for penal, os prazos correm em dias corridos (Art. 798 CPP) e a data certa pode ser \
                       anterior. Informe a área no processo.";
const OTHER_AREA: &str = "Este processo não é da área penal, e o prazo está contado em dias corridos, pela regra do CPP. \
                          No processo civil os prazos correm em dias úteis (Art. 219 CPC). Nos procedimentos do ECA \
                          correm em dias corridos (Art. 152, § 2º, da Lei 8.069/1990). Confira o tipo de prazo.";

/// `acts` are the ones the deadline comes from; their organs may say what the case does not.
pub fn warn_kind_against_area(
    calculation: &mut Calculation,
    request: &DeadlineRequest,
    legal_case: &LegalCase,
    acts: &[Act],
) {
    let Some(message) = mismatch(request, legal_case, is_about_children(legal_case, acts)) else {
        return;
    };
    calculation.warnings.push(Warning {
        code: "kind_against_area".to_string(),
        message: message.to_string(),
    });
}

/// The warning for a stored deadline that is counted again: a new count would lose the one it had.
pub async fn warn_counted_again(
    calculation: &mut Calculation,
    request: &DeadlineRequest,
    deadline: &Deadline,
) -> laravel::Result<()> {
    let legal_case = LegalCase::query()
        .filter(LegalCase::id.eq(deadline.legal_case_id) & LegalCase::firm_id.eq(deadline.firm_id))
        .first_or_fail()
        .await?;
    let acts = acts_of(deadline.firm_id, deadline.id).await?;
    warn_kind_against_area(calculation, request, &legal_case, &acts);
    Ok(())
}

/// Whether an organ or a court is one of the "infância", as in "Vara da Infância e da Juventude".
fn is_about_children(legal_case: &LegalCase, acts: &[Act]) -> bool {
    let of_case = [&legal_case.court_unit, &legal_case.court];
    let of_acts = acts.iter().flat_map(|act| [&act.organ, &act.court]);
    of_case
        .into_iter()
        .chain(of_acts)
        .flatten()
        .any(|name| fold(name).contains("infancia"))
}

fn mismatch(request: &DeadlineRequest, legal_case: &LegalCase, children: bool) -> Option<&'static str> {
    let backward = request.trigger_kind == TriggerKind::BackwardFromEvent;
    let unknown_area = legal_case.practice_area.is_none();
    match (legal_case.is_criminal(), request.kind) {
        (true, DeadlineKind::Procedural) if backward => Some(CRIMINAL_CASE_BACKWARD),
        (true, DeadlineKind::Procedural) => Some(CRIMINAL_CASE),
        (true, DeadlineKind::Substantive) => Some(CRIMINAL_CASE_SUBSTANTIVE),
        (false, DeadlineKind::Criminal) if !unknown_area => Some(OTHER_AREA),
        (false, DeadlineKind::Procedural) if children && backward => Some(CHILDHOOD_BACKWARD),
        (false, DeadlineKind::Procedural) if children => Some(CHILDHOOD),
        // The labour courts have no criminal cases, and a count back from a hearing has no criminal one.
        (false, DeadlineKind::Procedural) if unknown_area && !backward && !request.court.is_labour_justice() => {
            Some(NO_AREA)
        }
        _ => None,
    }
}
