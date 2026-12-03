//! Filing a deadline in court with its mandatory proof (#29, ADR 0015).

use laravel::auth::Authenticated;
use laravel::http::UploadedFile;
use laravel::prelude::*;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::DeadlinePolicy;
use crate::models::User;
use crate::models::deadline_workflow::{file, find_visible, invalid, parse_local_timestamp};
use crate::models::filing_proof::NewFilingProof;

#[laravel::input]
#[validate(authenticated)]
pub struct FilingInput {
    #[validate(
        required.message("Anexe o comprovante de protocolo."),
        mimes("application/pdf", "image/jpeg", "image/png").message("Envie um arquivo PDF, JPG ou PNG."),
        max_kilobytes(5120).message("O comprovante deve ter no máximo 5 MB.")
    )]
    pub proof: UploadedFile,
    #[validate(
        required.message("Informe o número do protocolo."),
        max_length(100).message("Use no máximo :max caracteres.")
    )]
    pub protocol_number: String,
    #[validate(required.message("Informe a data e a hora do protocolo."))]
    pub filed_at: String,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(deadline_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let (deadline, legal_case) = find_visible(&user, ctx.firm.id, deadline_id).await?;
    user.authorize(DeadlinePolicy::work, &deadline).await?;
    let input = request.validate::<FilingInput>().await?;
    let filed_at = parse_local_timestamp(&input.filed_at)
        .ok_or_else(|| invalid("filed_at", "Informe uma data e hora válidas."))?;

    let filing = file(
        deadline,
        &legal_case,
        &user,
        NewFilingProof {
            file: &input.proof,
            protocol_number: input.protocol_number.trim().to_string(),
            filed_at,
        },
    )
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
