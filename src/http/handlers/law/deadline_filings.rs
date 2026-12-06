//! Filing a deadline in court with its mandatory proof (#29, ADR 0015).

use laravel::auth::Authenticated;
use laravel::prelude::*;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::DeadlinePolicy;
use crate::models::User;
use crate::models::deadline_workflow::{file, find_visible, invalid, parse_local_timestamp};
use crate::models::filing_proof::{MAX_PROOF_KILOBYTES, NewFilingProof};

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(deadline_id): Params<i64>,
    request: super::secure_upload::SecureMultipartRequest,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let (deadline, legal_case) = find_visible(&user, ctx.firm.id, deadline_id).await?;
    user.authorize(DeadlinePolicy::work, &deadline).await?;
    let input = super::secure_upload::parse(request, "proof", MAX_PROOF_KILOBYTES as usize * 1024).await?;
    let protocol_number = input
        .fields
        .get("protocol_number")
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| invalid("protocol_number", "Informe o número do protocolo."))?;
    if protocol_number.chars().count() > 100 {
        return Err(invalid("protocol_number", "Use no máximo 100 caracteres."));
    }
    let filed_at_input = input
        .fields
        .get("filed_at")
        .map(String::as_str)
        .ok_or_else(|| invalid("filed_at", "Informe a data e a hora do protocolo."))?;
    let filed_at =
        parse_local_timestamp(filed_at_input).ok_or_else(|| invalid("filed_at", "Informe uma data e hora válidas."))?;

    let filing = Box::pin(file(
        deadline,
        &legal_case,
        &user,
        NewFilingProof {
            bytes: input.bytes,
            protocol_number: protocol_number.to_string(),
            filed_at,
        },
    ))
    .await?;

    let redirect = Redirect::to(format!("/erp/juridico/prazos/{}", filing.deadline.id));
    if filing.late {
        return Ok(redirect.with(
            "warning",
            format!(
                "Protocolo registrado após o prazo fatal, no horário local do juízo ({}; Art. 213, parágrafo único, \
                 CPC). Verifique a tempestividade antes da conferência.",
                filing.time_zone
            ),
        ));
    }
    Ok(redirect.with(
        "status",
        "Protocolo registrado. Aguardando conferência por outra pessoa.",
    ))
}
