//! Whether the kind of count fits the case (#519). A civil count in a criminal case gives a date that is too late, so the
//! warning is in the preview and in the stored calculation. It never changes a date.

use crate::models::LegalCase;
use crate::support::deadlines::{Calculation, DeadlineKind, DeadlineRequest, TriggerKind, Warning};

const CRIMINAL_CASE: &str = "Este processo é da área penal, e o prazo está contado em dias úteis, pela regra do CPC. O \
                             prazo processual penal corre em dias corridos (Art. 798 CPP): a data certa pode ser \
                             anterior. Confira o tipo de prazo.";
const CRIMINAL_CASE_BACKWARD: &str = "Este processo é da área penal, e o prazo está contado para trás, em dias úteis, \
                                      pela regra do CPC. Confira se ela vale para este ato: no processo penal os \
                                      prazos correm em dias corridos (Art. 798 CPP).";
const CRIMINAL_CASE_SUBSTANTIVE: &str = "Este processo é da área penal. Prazos de direito penal, como a decadência do \
                                         direito de queixa, incluem o dia do começo (Art. 10 CP), e esta contagem o \
                                         exclui: a data certa pode ser anterior.";
const NO_AREA: &str = "O processo está sem área de atuação, e o prazo está contado em dias úteis, pela regra do CPC. Se \
                       ele for penal, os prazos correm em dias corridos (Art. 798 CPP) e a data certa pode ser \
                       anterior. Informe a área no processo.";
const OTHER_AREA: &str = "Este processo não é da área penal, e o prazo está contado em dias corridos, pela regra do CPP. \
                          No processo civil os prazos correm em dias úteis (Art. 219 CPC). Nos procedimentos do ECA \
                          correm em dias corridos (Art. 152, § 2º, da Lei 8.069/1990). Confira o tipo de prazo.";

pub fn warn_kind_against_area(calculation: &mut Calculation, request: &DeadlineRequest, legal_case: &LegalCase) {
    let Some(message) = mismatch(request, legal_case) else {
        return;
    };
    calculation.warnings.push(Warning {
        code: "kind_against_area".to_string(),
        message: message.to_string(),
    });
}

fn mismatch(request: &DeadlineRequest, legal_case: &LegalCase) -> Option<&'static str> {
    let backward = request.trigger_kind == TriggerKind::BackwardFromEvent;
    let unknown_area = legal_case.practice_area.is_none();
    match (legal_case.is_criminal(), request.kind) {
        (true, DeadlineKind::Procedural) if backward => Some(CRIMINAL_CASE_BACKWARD),
        (true, DeadlineKind::Procedural) => Some(CRIMINAL_CASE),
        (true, DeadlineKind::Substantive) => Some(CRIMINAL_CASE_SUBSTANTIVE),
        (false, DeadlineKind::Criminal) if !unknown_area => Some(OTHER_AREA),
        // The labour courts have no criminal cases, and a count back from a hearing has no criminal one.
        (false, DeadlineKind::Procedural) if unknown_area && !backward && !request.court.is_labour_justice() => {
            Some(NO_AREA)
        }
        _ => None,
    }
}
