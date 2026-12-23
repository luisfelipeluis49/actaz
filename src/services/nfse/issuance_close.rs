//! Final ways out of an attempt that will not be issued: discarding a `preparada` that never left, and an
//! administrator's closing of an attempt without a note (#459, ADR 0086, table in §5).
//!
//! The state is read again under the locks, so a sender that is still at work gets a conflict on its own
//! update and sends nothing. A lookup that is still at work can bring a note afterwards: `issuance_found` then
//! opens the attempt again.

use laravel::crypt;
use laravel::db::{self, Transaction};

use crate::models::deadline_workflow::invalid;
use crate::models::{Firm, FirmPolicy, User};

use super::issuance_locks::{audit_document_tx, lock_invoice_tx, share_firm_tx};
use super::issuance_queries::STALE_INFLIGHT_SECS;
use super::state_notes::{CODE_CONFLICT, CODE_NOTE_SEEN};

/// One document of one invoice, as the page named it.
#[derive(Clone, Copy, Debug)]
pub struct AttemptRef {
    pub firm_id: i64,
    pub invoice_id: i64,
    pub document_id: i64,
}

/// What an administrator's closing ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClosedAttempt {
    /// No request of this attempt ever left ActaZ.
    NothingSent,
    /// A request left, and the authority clearly has no note for it.
    NoteNotFound,
}

impl ClosedAttempt {
    const fn status(self) -> &'static str {
        match self {
            Self::NothingSent => "descartada",
            Self::NoteNotFound => "encerrada_sem_nota",
        }
    }
}

#[derive(db::FromRow)]
struct AttemptRow {
    environment: String,
    status: String,
    rejection_code: Option<String>,
    nothing_sent: bool,
    not_found_confirmed: bool,
    is_stale: bool,
    revision: i64,
}

/// Discards a `preparada` whose sender stopped before sending. The caller checks who may issue.
pub async fn discard_prepared(attempt: AttemptRef, actor: &User) -> laravel::Result<()> {
    db::transaction(async |tx| {
        let row = lock_attempt_tx(tx, attempt).await?;
        if row.status != "preparada" {
            return Err(invalid(
                "nfse",
                "Só é possível descartar uma tentativa que ainda não foi enviada. Atualize a página para ver a situação atual.",
            ));
        }
        if !row.is_stale {
            return Err(invalid(
                "nfse",
                "Esta tentativa ainda pode estar em andamento. Aguarde 2 minutos antes de descartar.",
            ));
        }
        finish_attempt_tx(tx, attempt, &row, ClosedAttempt::NothingSent.status(), None, actor.id).await?;
        let subject = (attempt.invoice_id, attempt.document_id);
        audit_document_tx(tx, attempt.firm_id, actor.id, subject, "finance.nfse.discarded").await
    })
    .await
}

/// Closes an attempt without a note. Administrators only, with a reason. When a production request may have
/// left, it also needs a clear "not found" from the authority and the person's own check on the portal.
pub async fn close_attempt(
    firm: &Firm,
    attempt: AttemptRef,
    reason_text: &str,
    confirm_no_note: bool,
    actor: &User,
) -> laravel::Result<ClosedAttempt> {
    if !FirmPolicy::manage_site_identity(actor, firm).await {
        return Err(laravel::abort_with(
            403,
            "Apenas administradores do escritório podem encerrar uma tentativa de NFS-e.",
        ));
    }
    db::transaction(async |tx| {
        let row = lock_attempt_tx(tx, attempt).await?;
        let closed = closing_allowed(&row)?;
        let note_may_exist = closed == ClosedAttempt::NoteNotFound && row.environment == "producao";
        if note_may_exist && !confirm_no_note {
            return Err(invalid(
                "confirm_no_note",
                "Confirme que conferiu no portal da autoridade fiscal que não existe nota válida com este número.",
            ));
        }
        let reason = encrypted_reason(reason_text)?;
        finish_attempt_tx(tx, attempt, &row, closed.status(), Some(&reason), actor.id).await?;
        let subject = (attempt.invoice_id, attempt.document_id);
        audit_document_tx(
            tx,
            attempt.firm_id,
            actor.id,
            subject,
            "finance.nfse.closed_without_note",
        )
        .await?;
        Ok(closed)
    })
    .await
}

fn closing_allowed(row: &AttemptRow) -> laravel::Result<ClosedAttempt> {
    let code = row.rejection_code.as_deref();
    let (conflict, note_seen) = (code == Some(CODE_CONFLICT), code == Some(CODE_NOTE_SEEN));
    match row.status.as_str() {
        // A test note is never registered on the invoice, so this is the only way out besides the lookup.
        "incerta" if note_seen && row.environment != "producao" => Ok(ClosedAttempt::NoteNotFound),
        "incerta" if note_seen => Err(invalid(
            "nfse",
            "A autoridade fiscal informou uma nota para esta tentativa. Consulte o resultado de novo ou registre a nota na fatura.",
        )),
        "incerta" | "nao_localizada" if row.nothing_sent && !conflict => Ok(ClosedAttempt::NothingSent),
        // A test note has no legal value, so it needs neither the wait nor the check on the portal.
        "nao_localizada" if row.not_found_confirmed || row.environment != "producao" => Ok(ClosedAttempt::NoteNotFound),
        "nao_localizada" => Err(invalid(
            "nfse",
            "Consulte o resultado de novo antes de encerrar. A consulta precisa ser feita pelo menos 2 minutos depois do último envio e não encontrar a nota.",
        )),
        "incerta" => Err(invalid(
            "nfse",
            "O pedido pode ter chegado à autoridade fiscal e o resultado ainda é desconhecido. Consulte o resultado antes de encerrar.",
        )),
        _ => Err(invalid(
            "nfse",
            "Esta tentativa não pode ser encerrada na situação atual. Atualize a página.",
        )),
    }
}

fn encrypted_reason(reason_text: &str) -> laravel::Result<String> {
    let reason = reason_text.trim();
    if !(15..=255).contains(&reason.chars().count()) {
        return Err(invalid(
            "reason_text",
            "Informe uma justificativa entre 15 e 255 caracteres.",
        ));
    }
    crypt::encrypt_string(reason)
}

async fn lock_attempt_tx(tx: &mut Transaction<'_>, attempt: AttemptRef) -> laravel::Result<AttemptRow> {
    share_firm_tx(tx, attempt.firm_id).await?;
    lock_invoice_tx(tx, attempt.firm_id, attempt.invoice_id).await?;
    tx.query(
        "SELECT environment, status, rejection_code, nothing_sent,
                (not_found_confirmed_at IS NOT NULL) AS not_found_confirmed,
                (COALESCE(last_request_at, updated_at)
                    < NOW() - make_interval(secs => $4::double precision)) AS is_stale,
                revision
         FROM nfse_documents
         WHERE firm_id = $1 AND invoice_id = $2 AND id = $3 FOR UPDATE",
    )
    .bind(attempt.firm_id)
    .bind(attempt.invoice_id)
    .bind(attempt.document_id)
    .bind(STALE_INFLIGHT_SECS)
    .select_one_as::<AttemptRow>()
    .await?
    .ok_or_else(|| laravel::abort(404))
}

/// The reason goes to the column of the cancellation reason, which key rotation and contact erasure cover.
async fn finish_attempt_tx(
    tx: &mut Transaction<'_>,
    attempt: AttemptRef,
    row: &AttemptRow,
    status: &str,
    enc_reason: Option<&str>,
    actor_id: i64,
) -> laravel::Result<()> {
    let updated = tx
        .query(
            "UPDATE nfse_documents
             SET status = $1, cancellation_reason_encrypted = $2, cancelled_at = NOW(), cancelled_by_user_id = $3,
                 revision = revision + 1, updated_at = NOW()
             WHERE firm_id = $4 AND id = $5 AND status = $6 AND revision = $7",
        )
        .bind(status)
        .bind(enc_reason)
        .bind(actor_id)
        .bind(attempt.firm_id)
        .bind(attempt.document_id)
        .bind(&row.status)
        .bind(row.revision)
        .update()
        .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    Ok(())
}
