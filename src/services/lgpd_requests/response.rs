use laravel::crypt;
use laravel::db::{self, Transaction};

use super::export::RESTRICTED_RECORDS_NOTICE;
use super::{RequestAction, find_for_firm, record_event_in, revision_conflict};
use crate::models::DataSubjectRequest;
use crate::support::validation::field_error;

pub async fn send_response(
    firm_id: i64,
    request_id: i64,
    actor_user_id: i64,
    expected_revision: i64,
    response_text: &str,
) -> laravel::Result<DataSubjectRequest> {
    let trimmed = response_text.trim();
    if trimmed.is_empty() {
        return Err(laravel::abort_with(422, "Informe o texto da resposta ao titular."));
    }

    let req = find_for_firm(firm_id, request_id).await?;
    ensure_respondable(&req, expected_revision)?;

    let response_channel = if req.channel == "client_portal" {
        "portal"
    } else {
        "manual"
    };
    let encrypted = crypt::encrypt_string(trimmed)?;
    let next_status = if matches!(req.status.as_str(), "recebida" | "em_analise") {
        "atendida"
    } else {
        req.status.as_str()
    };
    let action = RequestAction::new(firm_id, request_id, actor_user_id, expected_revision);

    db::transaction(async |tx| {
        update_response_in(tx, &action, encrypted, response_channel, next_status).await?;
        record_response_in(tx, &action, response_channel, next_status, &req.status).await
    })
    .await?;

    find_for_firm(firm_id, request_id).await
}

fn ensure_respondable(req: &DataSubjectRequest, expected_revision: i64) -> laravel::Result<()> {
    if req.status == "identidade_pendente" {
        return Err(laravel::abort_with(
            422,
            "Verifique a identidade do titular antes de registrar a resposta.",
        ));
    }
    if req.revision != expected_revision {
        return Err(revision_conflict());
    }
    if awaits_deletion_decision(req) {
        return Err(field_error(
            "response_text",
            "Falta a decisão sobre a eliminação. Registre a decisão em \"Matriz de decisão de eliminação\" antes de enviar a resposta: sem ela, o pedido continua aberto.",
        ));
    }
    Ok(())
}

/// The answer to a deletion request says what was done. Before the decision nothing was done, and sending an answer
/// would close the request without the second person who has to decide (ADR 0063 §5).
fn awaits_deletion_decision(req: &DataSubjectRequest) -> bool {
    req.is_deletion_type() && req.is_open()
}

async fn update_response_in(
    tx: &mut Transaction<'_>,
    action: &RequestAction,
    encrypted: String,
    response_channel: &str,
    next_status: &str,
) -> laravel::Result<()> {
    let updated = tx
        .query(
            "UPDATE data_subject_requests
             SET response_text_encrypted = $4,
                 response_sent_at = now(),
                 response_channel = $5,
                 status = $6,
                 decided_by_user_id = COALESCE(decided_by_user_id, $7),
                 decided_at = COALESCE(decided_at, now()),
                 revision = revision + 1,
                 updated_at = now()
             WHERE firm_id = $1 AND id = $2 AND revision = $3",
        )
        .bind(action.firm_id)
        .bind(action.request_id)
        .bind(action.expected_revision)
        .bind(encrypted)
        .bind(response_channel)
        .bind(next_status)
        .bind(action.actor_user_id)
        .update()
        .await?;
    if updated != 1 {
        return Err(revision_conflict());
    }
    Ok(())
}

async fn record_response_in(
    tx: &mut Transaction<'_>,
    action: &RequestAction,
    response_channel: &str,
    next_status: &str,
    from_status: &str,
) -> laravel::Result<()> {
    let summary = if response_channel == "portal" {
        "Resposta registrada e disponibilizada no Portal do Cliente."
    } else {
        "Resposta registrada para envio manual ao titular."
    };
    record_event_in(
        tx,
        action.firm_id,
        action.request_id,
        Some(action.actor_user_id),
        "staff",
        "response_sent",
        Some(from_status),
        Some(next_status),
        Some(summary),
    )
    .await
}

pub fn default_response_template(request_type: &str, status: &str, reason: Option<&str>) -> String {
    let reason_note = reason
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|r| format!("\n\nFundamentação: {r}"))
        .unwrap_or_default();

    match (request_type, status) {
        ("acesso" | "portabilidade", _) => format!(
            "Em atendimento à sua solicitação com base no art. 18 da LGPD, disponibilizamos o pacote com os dados pessoais tratados pelo escritório, excluídos conteúdos sob segredo de justiça, credenciais e documentos protegidos por sigilo profissional. {RESTRICTED_RECORDS_NOTICE}{reason_note}"
        ),
        ("eliminacao" | "anonimizacao_bloqueio_eliminacao", "negada") => format!(
            "Analisamos sua solicitação de eliminação/anonimização (art. 18, IV e VI, da LGPD). A solicitação não foi atendida e os dados permanecem conservados pelo escritório.{reason_note}"
        ),
        ("eliminacao" | "anonimizacao_bloqueio_eliminacao", "negada_parcial") => format!(
            "Analisamos sua solicitação de eliminação/anonimização (art. 18, IV e VI, da LGPD). Os dados desnecessários foram eliminados ou anonimizados; os registros vinculados a processos, contratos em curso ou obrigações legais/fiscais permanecem conservados nos termos dos arts. 7º, VI, e 16, I, da LGPD.{reason_note}"
        ),
        ("eliminacao" | "anonimizacao_bloqueio_eliminacao", _) => format!(
            "Sua solicitação de eliminação/anonimização foi atendida integralmente nos termos do art. 18 da LGPD.{reason_note}"
        ),
        ("correcao", _) => format!(
            "Os dados cadastrais informados foram atualizados conforme solicitado (art. 18, III, da LGPD).{reason_note}"
        ),
        ("revogacao_consentimento", _) => format!(
            "Seu pedido de revogação de consentimento (art. 18, IX, da LGPD) foi registrado e aplicado aos canais de comunicação.{reason_note}"
        ),
        ("confirmacao", _) => format!(
            "Confirmamos a existência de tratamento de dados pessoais pelo escritório para as finalidades contratuais e de exercício regular de direitos (arts. 7º, V e VI, e 18, I, da LGPD).{reason_note}"
        ),
        _ => format!(
            "Sua solicitação prevista no art. 18 da LGPD foi analisada e respondida pelo escritório.{reason_note}"
        ),
    }
}

/// The ready answers of an open deletion request, one per decision of the form. Executing the erasure and keeping
/// records under retention end the same way: what the data allows. So both say that, and only a refusal differs.
pub fn deletion_response_templates(
    request_type: &str,
    can_erase_completely: bool,
    reason: Option<&str>,
) -> serde_json::Value {
    let outcome = if can_erase_completely {
        "atendida"
    } else {
        "negada_parcial"
    };
    let executed = default_response_template(request_type, outcome, reason);
    serde_json::json!({
        "atendida": executed,
        "negada_parcial": executed,
        "negada": default_response_template(request_type, "negada", reason),
    })
}
