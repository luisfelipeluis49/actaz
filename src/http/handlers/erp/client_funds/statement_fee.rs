//! The question of which month or instalment a fee kept from the client's money pays for (#519, ADR 0099).
use super::*;
use crate::services::fee_billing::SourceView;

/// The open months and instalments of a case that this person may see.
#[derive(Serialize)]
pub(super) struct FeeChoiceView {
    case_id: i64,
    contact_ids: Vec<i64>,
    reference: String,
    sources: Vec<SourceView>,
}

#[derive(Serialize)]
pub(super) struct FeeQuestion {
    /// "Mês 03/2027"; `None` when nobody answered.
    said: Option<String>,
    choices: Vec<FeeChoiceView>,
}

pub(super) async fn visible_fee_choices(
    user: &User,
    ctx: &FirmContext,
    choices: Vec<client_funds::FeeChoice>,
) -> laravel::Result<Vec<FeeChoiceView>> {
    let mut visible = Vec::new();
    for choice in choices {
        if !LegalCase::can_view_id(user.id, ctx.firm.id, Some(choice.case_id)).await? {
            continue;
        }
        let case = LegalCase::find_visible(user.id, ctx.firm.id, choice.case_id).await?;
        if case.is_sealed {
            SealedCaseView::record(user.id, &case, "client_fund_case_option").await?;
        }
        let text = case.text();
        visible.push(FeeChoiceView {
            case_id: choice.case_id,
            contact_ids: choice.contact_ids,
            reference: text.case_number.unwrap_or_else(|| "Processo sem número".to_owned()),
            sources: choice.sources,
        });
    }
    Ok(visible)
}

/// `None` when the statement kept no fee without a title, or its client has no monthly or fixed fee.
pub(super) async fn statement_question(
    user: &User,
    ctx: &FirmContext,
    statement_id: i64,
) -> laravel::Result<Option<FeeQuestion>> {
    let Some(kept) = client_funds::statement_fee(ctx.firm.id, statement_id, user.id).await? else {
        return Ok(None);
    };
    let mut choices = client_funds::fee_choices(ctx.firm.id).await?;
    choices.retain(|choice| match kept.only_case_id {
        Some(case_id) => choice.case_id == case_id,
        None => Some(choice.case_id) == kept.case_id || choice.contact_ids.contains(&kept.contact_id),
    });
    let choices = visible_fee_choices(user, ctx, choices).await?;
    if choices.is_empty() && kept.said.is_none() {
        return Ok(None);
    }
    Ok(Some(FeeQuestion {
        said: said(kept, &choices),
        choices,
    }))
}

/// Names the case too when it is not the case of the money.
fn said(kept: client_funds::StatementFee, choices: &[FeeChoiceView]) -> Option<String> {
    let said = kept.said?;
    let Some(case_id) = kept.said_case_id.filter(|_| kept.said_case_id != kept.case_id) else {
        return Some(said);
    };
    let case = choices.iter().find(|choice| choice.case_id == case_id);
    let case = case.map_or("Processo restrito", |choice| choice.reference.as_str());
    Some(format!("{said} · {case}"))
}

#[laravel::input]
#[validate(authenticated)]
pub(super) struct StatementFeeInput {
    fee_case_id: Option<i64>,
    /// `mes:<yyyy-mm>`, `parcela:<id>` or `nenhum`.
    #[validate(required.message("Escolha o mês ou a parcela, ou diga que é um valor à parte."))]
    fee_target: String,
}

pub(super) async fn set_statement_fee(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    ensure_exists(ctx.firm.id, "client_fund_statements", id).await?;
    if !statement_visible(&user, &ctx, id).await? {
        return Err(laravel::abort(404));
    }
    let form: StatementFeeInput = request.validate().await?;
    if let Some(case_id) = form.fee_case_id {
        record_case_view(&user, &ctx, case_id, "client_fund_statement").await?;
    }
    let answer = client_funds::FeeFor {
        case_id: form.fee_case_id,
        target: &form.fee_target,
    };
    client_funds::set_statement_fee(ctx.firm.id, id, answer, (ctx.membership.id, user.id)).await?;
    Ok(Redirect::to(format!("{PATH}/prestacoes/{id}")).with("status", "Referência do honorário salva."))
}
