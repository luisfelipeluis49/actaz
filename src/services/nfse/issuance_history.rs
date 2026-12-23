//! What a finished attempt still forbids. The active states are refused elsewhere by name, so a final
//! state allows everything unless it is listed here (#459, ADR 0086, table in §5).

use laravel::db::{self, Transaction};

use crate::models::deadline_workflow::invalid;

use super::state_notes::CODE_REPLACED;

const CLOSED_WITHOUT_NOTE: &str = "Uma tentativa anterior foi encerrada depois de um envio que pode ter chegado à autoridade fiscal. Para não haver duas notas, o ActaZ não emite outra NFS-e para esta fatura. Se ela precisar de nota, emita no portal e registre o número aqui.";
const REPLACED: &str = "A nota desta fatura foi cancelada por substituição, e a nota substituta continua válida. Registre a nota substituta na fatura em vez de emitir outra.";
const REGISTERED: &str = "A nota desta fatura já foi registrada por um administrador. O ActaZ não emite outra.";
/// The authority returned a note for an attempt that was already closed, and an administrator closed that conflict.
const CAME_LATE: &str = "A nota de uma tentativa desta fatura apareceu depois do encerramento. Para não haver duas notas, o ActaZ não emite outra NFS-e para esta fatura. Se ela precisar de nota, registre aqui a que vale.";

const SECOND_NOTE_SQL: &str = "SELECT status FROM nfse_documents
    WHERE firm_id = $1 AND invoice_id = $2 AND environment = 'producao'
      AND (status IN ('encerrada_sem_nota', 'encerrada_nota_manual')
           OR (status = 'encerrada_conflito' AND reopened_late)
           OR (status = 'cancelada' AND rejection_code = $3))
    ORDER BY id DESC LIMIT 1";

fn reason(status: Option<&str>) -> Option<&'static str> {
    status.map(|status| match status {
        "cancelada" => REPLACED,
        "encerrada_nota_manual" => REGISTERED,
        "encerrada_conflito" => CAME_LATE,
        _ => CLOSED_WITHOUT_NOTE,
    })
}

/// Why ActaZ may not issue another note for this invoice, if it may not. Test notes are never limited.
pub(super) async fn second_note_risk(
    firm_id: i64,
    invoice_id: i64,
    environment: &str,
) -> laravel::Result<Option<String>> {
    if environment != "producao" {
        return Ok(None);
    }
    let status = db::default_connection()?
        .query(SECOND_NOTE_SQL)
        .bind(firm_id)
        .bind(invoice_id)
        .bind(CODE_REPLACED)
        .scalar::<String>()
        .await?;
    Ok(reason(status.as_deref()).map(str::to_owned))
}

/// The same check under the lock on the invoice, before a number is claimed.
pub(super) async fn refuse_second_note_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    invoice_id: i64,
    environment: &str,
) -> laravel::Result<()> {
    if environment != "producao" {
        return Ok(());
    }
    let status = tx
        .query(SECOND_NOTE_SQL)
        .bind(firm_id)
        .bind(invoice_id)
        .bind(CODE_REPLACED)
        .scalar::<String>()
        .await?;
    match reason(status.as_deref()) {
        Some(text) => Err(invalid("nfse", text)),
        None => Ok(()),
    }
}

/// `true` while a substitute note exists at the authority and the invoice does not have it yet.
pub(super) async fn substitute_missing_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    invoice_id: i64,
) -> laravel::Result<bool> {
    Ok(tx
        .query(
            "SELECT d.id FROM nfse_documents d
             JOIN invoices i ON i.firm_id = d.firm_id AND i.id = d.invoice_id
             WHERE d.firm_id = $1 AND d.invoice_id = $2 AND d.environment = 'producao'
               AND d.status = 'cancelada' AND d.rejection_code = $3
               AND i.nsfe_number IS NULL AND i.nsfe_issued_on IS NULL AND i.nsfe_xml_encrypted IS NULL
             LIMIT 1",
        )
        .bind(firm_id)
        .bind(invoice_id)
        .bind(CODE_REPLACED)
        .scalar::<i64>()
        .await?
        .is_some())
}
