use laravel::crypt;
use laravel::db;

use super::{find_for_firm, record_event_in};
use crate::models::DataSubjectRequest;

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
    if req.status == "identidade_pendente" {
        return Err(laravel::abort_with(
            422,
            "Verifique a identidade do titular antes de registrar a resposta.",
        ));
    }
    if req.revision != expected_revision {
        return Err(laravel::abort_with(
            409,
            "A solicitação foi alterada por outro usuário. Recarregue a página antes de continuar.",
        ));
    }

    let response_channel = if req.channel == "client_portal" {
        "portal"
    } else {
        "manual"
    };
    let encrypted = crypt::encrypt_string(trimmed)?;
    let from_status = req.status.clone();
    let next_status = if matches!(req.status.as_str(), "recebida" | "em_analise") {
        "atendida"
    } else {
        req.status.as_str()
    };

    db::transaction(async |tx| {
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
            .bind(firm_id)
            .bind(request_id)
            .bind(expected_revision)
            .bind(encrypted)
            .bind(response_channel)
            .bind(next_status)
            .bind(actor_user_id)
            .update()
            .await?;

        if updated != 1 {
            return Err(laravel::abort_with(
                409,
                "A solicitação foi alterada por outro usuário. Recarregue a página antes de continuar.",
            ));
        }

        record_event_in(
            tx,
            firm_id,
            request_id,
            Some(actor_user_id),
            "staff",
            "response_sent",
            Some(&from_status),
            Some(next_status),
            Some(if response_channel == "portal" {
                "Resposta registrada e disponibilizada no Portal do Cliente."
            } else {
                "Resposta registrada para envio manual ao titular."
            }),
        )
        .await
    })
    .await?;

    find_for_firm(firm_id, request_id).await
}

pub fn default_response_template(request_type: &str, status: &str, reason: Option<&str>) -> String {
    let reason_note = reason
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|r| format!("\n\nFundamentação: {r}"))
        .unwrap_or_default();

    match (request_type, status) {
        ("acesso" | "portabilidade", _) => format!(
            "Em atendimento à sua solicitação com base no art. 18 da LGPD, disponibilizamos o pacote com os dados pessoais tratados pelo escritório, excluídos conteúdos sob segredo de justiça, credenciais e documentos protegidos por sigilo profissional.{reason_note}"
        ),
        ("eliminacao" | "anonimizacao_bloqueio_eliminacao", "negada_parcial" | "negada") => format!(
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
