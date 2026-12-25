//! An answer that goes out while a deletion request waits for its decision (ADR 0063 §5). It has its own columns: the
//! request stays open, and the final answer still counts as not sent.

use laravel::crypt;
use laravel::db::{self, Transaction};
use laravel::time::civil::Date;

use super::{RequestAction, find_for_firm, record_event_in, revision_conflict};
use crate::models::DataSubjectRequest;
use crate::support::validation::field_error;

const FIELD: &str = "interim_text";

pub async fn send_interim_response(
    firm_id: i64,
    request_id: i64,
    actor_user_id: i64,
    expected_revision: i64,
    text: &str,
) -> laravel::Result<()> {
    let text = text.trim();
    if text.is_empty() {
        return Err(field_error(FIELD, "Escreva a resposta provisória."));
    }
    let request = find_for_firm(firm_id, request_id).await?;
    ensure_waiting(&request, expected_revision)?;
    let action = RequestAction::new(firm_id, request_id, actor_user_id, expected_revision);
    db::transaction(async |tx| {
        store_in(tx, &action, text).await?;
        record_event_in(
            tx,
            firm_id,
            request_id,
            Some(actor_user_id),
            "staff",
            "interim_response_sent",
            None,
            None,
            Some(text),
        )
        .await
    })
    .await
}

fn ensure_waiting(request: &DataSubjectRequest, expected_revision: i64) -> laravel::Result<()> {
    if request.status == "identidade_pendente" {
        return Err(field_error(
            FIELD,
            "Verifique a identidade do titular antes de enviar uma resposta.",
        ));
    }
    if request.revision != expected_revision {
        return Err(revision_conflict());
    }
    if !request.awaits_deletion_decision() {
        return Err(field_error(
            FIELD,
            "A resposta provisória serve só para um pedido de eliminação que ainda espera a decisão.",
        ));
    }
    Ok(())
}

async fn store_in(tx: &mut Transaction<'_>, action: &RequestAction, text: &str) -> laravel::Result<()> {
    let updated = tx
        .query(
            "UPDATE data_subject_requests
             SET interim_response_encrypted = $4, interim_response_sent_at = now(),
                 revision = revision + 1, updated_at = now()
             WHERE firm_id = $1 AND id = $2 AND revision = $3",
        )
        .bind(action.firm_id)
        .bind(action.request_id)
        .bind(action.expected_revision)
        .bind(crypt::encrypt_string(text)?)
        .update()
        .await?;
    if updated != 1 {
        return Err(revision_conflict());
    }
    Ok(())
}

/// The ready text. It promises the legal date only while that date can still be kept.
pub fn interim_template(due_on: Date, today: Date) -> String {
    let promise = if due_on >= today {
        format!("Enviaremos a resposta final até {}.", due_on.strftime("%d/%m/%Y"))
    } else {
        "Enviaremos a resposta final assim que a análise terminar.".to_owned()
    };
    format!(
        "Recebemos sua solicitação de eliminação/anonimização (art. 18, IV e VI, da LGPD). Ela está em análise, e até agora nada foi eliminado. {promise}"
    )
}
