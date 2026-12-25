//! Citations of a procedural deadline in the Justiça do Trabalho (#429). Only the words change: the days are the
//! engine's. The CLT comes first where it has its own rule (arts. 775 and 775-A); the CPC supports it, or fills the
//! gap, through CLT art. 769 (and CPC art. 15). Statutory text: docs/domain/deadlines.md §2c.

use super::{CourtRef, StepKind, TrailStep};

/// The article that suspends procedural deadlines from 20/12 to 20/01 in this court.
pub(super) fn recess_article(court: &CourtRef) -> &'static str {
    if court.is_labour_justice() {
        "Art. 775-A CLT"
    } else {
        "Art. 220 CPC"
    }
}

/// Rewrites the citations of a labour court's trail. The doubling step is left as it is: whether each doubling rule
/// of the CPC applies in labour procedure is open (docs/domain/deadlines.md §2c, TODO(legal)).
pub(super) fn cite(trail: &mut [TrailStep]) {
    for step in trail.iter_mut().filter(|step| step.kind != StepKind::Doubled) {
        if let Some(cited) = step.legal_basis.as_deref().and_then(labour_basis) {
            step.legal_basis = Some(cited.to_string());
        }
    }
}

/// The labour form of each CPC citation the engine writes. Any other text, such as a statute that binds labour courts
/// directly or the act behind a court calendar entry, stays as it is.
fn labour_basis(basis: &str) -> Option<&'static str> {
    Some(match basis {
        "Art. 219 CPC" => "Art. 775 CLT; Art. 219 CPC c/c art. 769 CLT",
        "Art. 220 CPC" => "Art. 775-A CLT; Art. 220 CPC c/c art. 769 CLT",
        "Art. 224, caput, CPC" => "Art. 775 CLT; Art. 224, caput, CPC c/c art. 769 CLT",
        "Arts. 219 e 224 CPC (contagem para trás)" => {
            "Art. 775 CLT; Arts. 219 e 224 CPC c/c art. 769 CLT (contagem para trás)"
        }
        "Art. 216 CPC" => "Art. 216 CPC c/c art. 769 CLT",
        "Art. 224 §1º CPC" => "Art. 224 §1º CPC c/c art. 769 CLT",
        "Art. 224 §1º CPC (por cautela)" => "Art. 224 §1º CPC c/c art. 769 CLT (por cautela)",
        "Art. 224 §2º CPC; Lei 11.419/2006, Art. 4º §3º" => {
            "Art. 224 §2º CPC c/c art. 769 CLT; Lei 11.419/2006, Art. 4º §3º"
        }
        "Art. 231 CPC" => "Art. 231 CPC c/c art. 769 CLT",
        "Art. 231, VII, CPC" => "Art. 231, VII, CPC c/c art. 769 CLT",
        "Art. 231, IX, CPC" => "Art. 231, IX, CPC c/c art. 769 CLT",
        "Art. 231, IX, CPC; Res. CNJ 455/2022, Art. 20, §3º-B" => {
            "Art. 231, IX, CPC c/c art. 769 CLT; Res. CNJ 455/2022, Art. 20, §3º-B"
        }
        _ => return None,
    })
}
