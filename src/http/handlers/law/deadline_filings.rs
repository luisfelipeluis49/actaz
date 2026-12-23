//! Filing a deadline in court with its mandatory proof (#29, ADR 0015).

use std::collections::HashMap;

use laravel::auth::Authenticated;
use laravel::prelude::*;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::DeadlinePolicy;
use crate::models::User;
use crate::models::deadline_workflow::{find_visible, invalid, parse_local_timestamp};
use crate::models::filing_proof::{MAX_PROOF_KILOBYTES, NewFilingProof};
use crate::services::deadline_workflow::{Filing, file};

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(deadline_id): Params<i64>,
    request: super::secure_upload::SecureMultipartRequest,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let (deadline, legal_case) = find_visible(&user, ctx.firm.id, deadline_id).await?;
    user.authorize(DeadlinePolicy::work, &deadline).await?;
    let input = super::secure_upload::parse(request, "proof", MAX_PROOF_KILOBYTES as usize * 1024).await?;
    let protocol_number = protocol_number(&input.fields)?;
    let filed_at = filed_at(&input.fields)?;

    let filing = Box::pin(file(
        deadline,
        &legal_case,
        &user,
        NewFilingProof {
            bytes: input.bytes,
            protocol_number,
            filed_at,
        },
    ))
    .await?;

    crate::services::webhooks_outbound::enqueue_event(
        ctx.firm.id,
        crate::services::webhooks_outbound::EVENT_DEADLINE_FILED,
        "deadline",
        filing.deadline.id,
        legal_case.is_sealed,
    )
    .await?;

    Ok(filing_redirect(&filing))
}

fn protocol_number(fields: &HashMap<String, String>) -> laravel::Result<String> {
    let number = fields
        .get("protocol_number")
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| invalid("protocol_number", "Informe o número do protocolo."))?;
    if number.chars().count() > 100 {
        return Err(invalid("protocol_number", "Use no máximo 100 caracteres."));
    }
    Ok(number.to_string())
}

fn filed_at(fields: &HashMap<String, String>) -> laravel::Result<laravel::time::Timestamp> {
    let value = fields
        .get("filed_at")
        .map(String::as_str)
        .ok_or_else(|| invalid("filed_at", "Informe a data e a hora do protocolo."))?;
    parse_local_timestamp(value).ok_or_else(|| invalid("filed_at", "Informe uma data e hora válidas."))
}

fn filing_redirect(filing: &Filing) -> Redirect {
    let redirect = Redirect::to(format!("/erp/juridico/prazos/{}", filing.deadline.id));
    if filing.late {
        return redirect.with(
            "warning",
            format!(
                "Protocolo registrado após o prazo fatal, no horário local do juízo ({}; Art. 213, parágrafo único, \
                 CPC). Verifique a tempestividade antes da conferência.",
                filing.time_zone
            ),
        );
    }
    redirect.with(
        "status",
        "Protocolo registrado. Aguardando conferência por outra pessoa.",
    )
}
