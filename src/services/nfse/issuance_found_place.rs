//! Where a note that the authority showed belongs, decided from the document and the invoice as they are now
//! (#459, table in ADR 0086 §5).

use laravel::db::{self, Transaction};

use super::issuance_close::AttemptRef;
use super::issuance_found::Finding;
use super::issuance_locks::lock_invoice_tx;
use super::state_notes::{CODE_CONFLICT, CODE_NOTE_SEEN};

pub(super) enum Place {
    /// `mirror_is_set`: the invoice already names this very note.
    Authorized {
        mirror_is_set: bool,
    },
    /// Without a guidance of its own, the provider's text about a foreign note applies.
    Conflict {
        detail: String,
        guidance: Option<&'static str>,
    },
    Seen,
    /// The document already says so.
    Known,
    /// The document holds another note that is settled.
    AnotherNoteStored,
}

#[derive(db::FromRow)]
pub(super) struct FoundDocRow {
    pub environment: String,
    pub status: String,
    rejection_code: Option<String>,
    nfse_number: Option<String>,
    access_key: Option<String>,
    reopened_late: bool,
    another_is_active: bool,
    invoice_is_cancelled: bool,
    invoice_has_note: bool,
    invoice_note_number: Option<String>,
}

impl FoundDocRow {
    pub(super) fn is_production(&self) -> bool {
        self.environment == "producao"
    }

    /// Ended without a note of its own, so a note that comes now comes late.
    pub(super) fn is_closed(&self) -> bool {
        !self.is_open() && !self.has_settled_note()
    }

    pub(super) fn comes_late(&self) -> bool {
        self.is_closed() || self.reopened_late
    }

    fn is_open(&self) -> bool {
        matches!(
            self.status.as_str(),
            "preparada" | "enviando" | "incerta" | "nao_localizada"
        )
    }

    fn has_settled_note(&self) -> bool {
        matches!(self.status.as_str(), "autorizada" | "cancelando" | "cancelada")
    }

    fn has_code(&self, code: &str) -> bool {
        self.rejection_code.as_deref() == Some(code)
    }

    /// The finding names nothing that the document does not already say.
    fn already_names(&self, finding: &Finding<'_>) -> bool {
        let (number, key) = (finding.number(), finding.access_key());
        (number.is_none() && key.is_none())
            || same_number(number, self.nfse_number.as_deref())
            || (key.is_some() && key == self.access_key.as_deref())
    }

    fn invoice_names(&self, finding: &Finding<'_>) -> bool {
        let recorded = self.invoice_note_number.as_deref();
        same_number(recorded, finding.number()) || (recorded.is_some() && recorded == finding.access_key())
    }
}

/// The number without spaces around it and without leading zeros: a person may type "00321" for "321".
pub(super) fn bare_number(number: &str) -> &str {
    let number = number.trim();
    Some(number.trim_start_matches('0'))
        .filter(|bare| !bare.is_empty())
        .unwrap_or(number)
}

fn same_number(one: Option<&str>, other: Option<&str>) -> bool {
    one.is_some() && one.map(bare_number) == other.map(bare_number)
}

/// Locks the invoice and then the document. Another attempt can only start under the lock on the invoice.
pub(super) async fn lock_found_doc_tx(tx: &mut Transaction<'_>, attempt: AttemptRef) -> laravel::Result<FoundDocRow> {
    lock_invoice_tx(tx, attempt.firm_id, attempt.invoice_id).await?;
    tx.query(
        "SELECT d.environment, d.status, d.rejection_code, d.nfse_number, d.access_key, d.reopened_late,
                EXISTS (SELECT 1 FROM nfse_documents o
                        WHERE o.firm_id = d.firm_id AND o.invoice_id = d.invoice_id
                          AND o.environment = d.environment AND o.id <> d.id AND NOT o.reopened_late
                          AND o.status IN ('preparada', 'enviando', 'autorizada', 'incerta', 'nao_localizada',
                                           'cancelando')) AS another_is_active,
                (d.environment = 'producao' AND i.status = 'cancelada') AS invoice_is_cancelled,
                (d.environment = 'producao' AND (i.nsfe_number IS NOT NULL OR i.nsfe_issued_on IS NOT NULL
                    OR i.nsfe_xml_encrypted IS NOT NULL)) AS invoice_has_note,
                i.nsfe_number AS invoice_note_number
         FROM nfse_documents d
         JOIN invoices i ON i.firm_id = d.firm_id AND i.id = d.invoice_id
         WHERE d.firm_id = $1 AND d.invoice_id = $2 AND d.id = $3 FOR UPDATE OF d",
    )
    .bind(attempt.firm_id)
    .bind(attempt.invoice_id)
    .bind(attempt.document_id)
    .select_one_as::<FoundDocRow>()
    .await?
    .ok_or_else(|| laravel::abort(404))
}

pub(super) fn choose_place(doc: &FoundDocRow, finding: &Finding<'_>) -> Place {
    if doc.has_settled_note() {
        return if doc.already_names(finding) {
            Place::Known
        } else {
            Place::AnotherNoteStored
        };
    }
    match finding {
        Finding::Ours(_) => place_of_our_note(doc, finding),
        // An administrator already explained this one.
        Finding::Foreign { .. } if doc.status == "encerrada_conflito" && doc.already_names(finding) => Place::Known,
        Finding::Foreign { detail, .. } => Place::Conflict {
            detail: (*detail).to_owned(),
            guidance: None,
        },
        Finding::Seen { .. } if sighting_is_known(doc, finding) => Place::Known,
        Finding::Seen { .. } => Place::Seen,
    }
}

/// A conflict says more than a sighting, and a note registered on the invoice by hand explains it.
fn sighting_is_known(doc: &FoundDocRow, finding: &Finding<'_>) -> bool {
    let explained = match doc.status.as_str() {
        "incerta" => doc.has_code(CODE_CONFLICT) || (doc.has_code(CODE_NOTE_SEEN) && names_no_new_number(doc, finding)),
        "encerrada_conflito" | "encerrada_nota_manual" => doc.already_names(finding),
        _ => false,
    };
    explained || (doc.is_closed() && doc.invoice_has_note && (finding.number().is_none() || doc.invoice_names(finding)))
}

/// The first number the authority gave stays.
fn names_no_new_number(doc: &FoundDocRow, finding: &Finding<'_>) -> bool {
    doc.nfse_number.is_some() || finding.number().is_none()
}

const TWO_NOTES: &str = "Confira no portal da autoridade fiscal as notas desta fatura. Se houver duas válidas, cancele lá a desta tentativa. Depois, um administrador pode encerrar a tentativa. Se só esta valer, encerre a tentativa, resolva a outra e registre esta nota na fatura.";
const TWO_TEST_NOTES: &str =
    "As duas são de teste, sem valor fiscal. Um administrador pode encerrar a tentativa mais antiga.";
const NOTE_OF_CANCELLED_INVOICE: &str =
    "Consulte o resultado de novo para o ActaZ assumir a nota. Depois, cancele a NFS-e.";

/// Our own note is adopted, unless a person has to decide first.
fn place_of_our_note(doc: &FoundDocRow, finding: &Finding<'_>) -> Place {
    let name = match finding.number() {
        Some(number) => format!("A nota nº {number} desta tentativa apareceu"),
        None => "A nota desta tentativa apareceu".to_owned(),
    };
    let conflict = |what: &str, guidance| Place::Conflict {
        detail: format!("{name} {what}"),
        guidance: Some(guidance),
    };
    let mirror_is_set = doc.invoice_has_note && doc.invoice_names(finding);
    if doc.another_is_active {
        let guidance = if doc.is_production() { TWO_NOTES } else { TWO_TEST_NOTES };
        return conflict(
            "depois do encerramento, e a fatura já tem outra tentativa ou outra nota.",
            guidance,
        );
    }
    if doc.comes_late() && doc.invoice_has_note && !mirror_is_set {
        return conflict(
            "depois do encerramento, e a fatura já tem outra nota registrada.",
            TWO_NOTES,
        );
    }
    // Only when it is reopened: the next lookup adopts the note, so that it can be cancelled from ActaZ.
    if doc.is_closed() && doc.invoice_is_cancelled {
        return conflict(
            "depois que a fatura foi cancelada, e pode estar válida.",
            NOTE_OF_CANCELLED_INVOICE,
        );
    }
    Place::Authorized { mirror_is_set }
}
