//! Answers about what a fee already charged (#519, ADR 0099).
use super::*;

#[laravel::input]
#[validate(authenticated)]
pub(super) struct TargetForm {
    /// `mes:<yyyy-mm>`, `parcela:<id>` or `nenhum`.
    #[validate(required.message("Escolha o mês ou a parcela, ou diga que é um valor à parte."))]
    fee_target: String,
}

#[laravel::input]
#[validate(authenticated)]
pub(super) struct PreviousFeeForm {
    /// `substitui` or `soma`.
    #[validate(required.message("Diga se este valor substitui o anterior ou se soma a ele."))]
    previous_fee: String,
    /// As in the form of a new version.
    replaced_versions: Option<Vec<i32>>,
}

/// Whether a new fee comes on top of the one before it; `None` for anything but the two answers.
pub(super) fn adds(answer: &str) -> Option<bool> {
    match answer {
        "soma" => Some(true),
        "substitui" => Some(false),
        _ => None,
    }
}

pub(super) async fn set_event_target(
    Authenticated(user): Authenticated<User>,
    Params((case_id, event_id)): Params<(i64, i64)>,
    request: Request,
) -> laravel::Result<Redirect> {
    let (ctx, _) = finance_case(&user, case_id).await?;
    let form: TargetForm = request.validate().await?;
    case_fees::set_event_target(ctx.firm.id, (case_id, event_id), &form.fee_target, user.id).await?;
    Ok(Redirect::to(case_fees_path(case_id)).with("status", "Referência do valor salva."))
}

pub(super) async fn answer_previous_fee(
    Authenticated(user): Authenticated<User>,
    Params((case_id, agreement_id)): Params<(i64, i64)>,
    request: Request,
) -> laravel::Result<Redirect> {
    let (ctx, _) = finance_case(&user, case_id).await?;
    let form: PreviousFeeForm = request.validate().await?;
    let message = "Diga se este valor substitui o anterior ou se soma a ele.";
    let adds = adds(&form.previous_fee).ok_or_else(|| field_error("previous_fee", message))?;
    let said = case_fees::PreviousFee {
        adds: Some(adds),
        replaced: form.replaced_versions.as_deref().unwrap_or_default(),
    };
    case_fees::answer_previous_fee(ctx.firm.id, (case_id, agreement_id), said, user.id).await?;
    Ok(Redirect::to(case_fees_path(case_id)).with("status", "Resposta sobre o valor anterior salva."))
}
