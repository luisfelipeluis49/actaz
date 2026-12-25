//! The confidentiality level of a case that is not sealed (ADR 0064).

use super::*;

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateCaseConfidentialityInput {
    #[validate(required.message("Escolha um nível."), one_of(["normal", "confidencial"]).message("Escolha um nível válido."))]
    pub confidentiality_level: String,
    #[validate(max_length(500).message("Use no máximo :max caracteres."))]
    pub reason: Option<String>,
}

pub async fn update_confidentiality(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    Valid(input): Valid<UpdateCaseConfidentialityInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let mut legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::update, &legal_case).await?;

    ensure_not_sealed(&legal_case)?;
    user.authorize(LegalCasePolicy::manage_access, &legal_case).await?;

    let current = legal_case.confidentiality_level.clone();
    let target = input.confidentiality_level.clone();
    if current == target {
        return Ok(Redirect::to(show_path(legal_case.id)));
    }
    let reason = required_reduction_reason(&current, &target, input.reason.as_deref())?;

    let change = json!({ "from": current, "to": target, "reason": reason });
    save_confidentiality(&user, ctx.firm.id, &mut legal_case, &target, change).await?;

    Ok(Redirect::to(show_path(legal_case.id)).with("status", "Nível de confidencialidade atualizado."))
}

fn ensure_not_sealed(legal_case: &LegalCase) -> laravel::Result<()> {
    if legal_case.is_sealed {
        let mut errors = InvalidInput::new();
        errors.add(
            "confidentiality_level".to_string(),
            "Para alterar o sigilo de um processo em segredo de justiça, use o fluxo de levantamento de sigilo."
                .to_string(),
        );
        return Err(errors.into());
    }
    Ok(())
}

async fn save_confidentiality(
    user: &User,
    firm_id: i64,
    legal_case: &mut LegalCase,
    target: &str,
    change: serde_json::Value,
) -> laravel::Result<()> {
    db::transaction(async |_| {
        update!(legal_case {
            confidentiality_level: target.to_string(),
        })
        .await?;
        if target != LEVEL_NORMAL {
            Box::pin(crate::services::case_act_explanations::revoke_for_sealed_case(
                firm_id,
                legal_case.id,
            ))
            .await?;
            Box::pin(crate::services::portal::disable_for_sealed_case(firm_id, legal_case.id)).await?;
        }
        let activity = "legal_case.confidentiality_changed";
        record_activity(
            Some(firm_id),
            Some(user.id),
            activity,
            Some(SUBJECT_TYPE),
            Some(legal_case.id),
            change,
        )
        .await?;
        if target == LEVEL_CONFIDENCIAL {
            let added = legal_case.add_initial_members(user.id).await?;
            log_added(user.id, legal_case, &added).await?;
        }
        Ok(())
    })
    .await
}

/// The trimmed reason; lowering the level requires one.
fn required_reduction_reason(current: &str, target: &str, reason: Option<&str>) -> laravel::Result<Option<String>> {
    let reason = reason.map(str::trim).filter(|r| !r.is_empty()).map(str::to_string);
    if level_rank(target) < level_rank(current) && reason.is_none() {
        let mut errors = InvalidInput::new();
        errors.add(
            "reason".to_string(),
            "Informe o motivo para reduzir o nível de confidencialidade.".to_string(),
        );
        return Err(errors.into());
    }
    Ok(reason)
}
