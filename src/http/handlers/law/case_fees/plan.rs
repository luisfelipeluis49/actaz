//! How a case bills its agreed fee: months or instalments (#519, ADR 0099).
use super::*;
use crate::services::fee_billing::{self, FeeBook, Month, PlanInput};
use serde_json::json;

#[laravel::input]
#[validate(authenticated)]
#[serde(deny_unknown_fields)]
pub(super) struct PlanForm {
    /// Of the plan that the page showed; 0 when there was none.
    revision: i32,
    /// `yyyy-mm`.
    first_month: Option<String>,
    last_month: Option<String>,
    pauses: Vec<PauseForm>,
    instalments: Vec<InstalmentForm>,
    charged_before_brl: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, laravel::validation::Validate)]
#[serde(deny_unknown_fields)]
struct PauseForm {
    from_month: String,
    to_month: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, laravel::validation::Validate)]
#[serde(deny_unknown_fields)]
struct InstalmentForm {
    due_on: String,
    amount_brl: String,
}

fn filled(text: Option<&String>) -> Option<&str> {
    text.map(|text| text.trim()).filter(|text| !text.is_empty())
}

pub(super) async fn save_plan(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let (ctx, _) = finance_case(&user, case_id).await?;
    let form: PlanForm = request.validate().await?;
    let member = active_member(&user, ctx.firm.id).await?;
    let pauses = form.pauses.iter().map(|pause| fee_billing::Pause {
        from_month: &pause.from_month,
        to_month: filled(pause.to_month.as_ref()),
    });
    let plan = PlanInput {
        case_id,
        revision: form.revision,
        first_month: filled(form.first_month.as_ref()),
        last_month: filled(form.last_month.as_ref()),
        pauses: pauses.collect(),
        instalments: typed_instalments(&form.instalments)?,
        charged_before_cents: charged_before(&form)?,
        membership_id: member.id,
        actor_id: user.id,
    };
    fee_billing::save_plan(ctx.firm.id, plan).await?;
    Ok(Redirect::to(case_fees_path(case_id)).with("status", "Cobrança do honorário salva."))
}

fn typed_instalments(parts: &[InstalmentForm]) -> laravel::Result<Vec<fee_billing::PlannedInstalment<'_>>> {
    let read = |part: &'_ InstalmentForm| {
        let message = "Informe o valor de cada parcela, como 1.500,00.";
        positive_cents(&part.amount_brl, "instalments", message)
    };
    let mut typed = Vec::new();
    for part in parts {
        typed.push(fee_billing::PlannedInstalment {
            due_on: &part.due_on,
            amount_cents: read(part)?,
        });
    }
    Ok(typed)
}

fn charged_before(form: &PlanForm) -> laravel::Result<i64> {
    let Some(typed) = filled(form.charged_before_brl.as_ref()) else {
        return Ok(0);
    };
    finance::parse_brl_cents(typed)
        .ok_or_else(|| field_error("charged_before_brl", "Informe um valor em reais, como 1.500,00."))
}

/// What the page shows of the plan; `None` when the fee in force is neither monthly nor fixed and nothing is left of one.
pub(super) async fn plan_view(firm_id: i64, case_id: i64) -> laravel::Result<Option<Value>> {
    let book = fee_billing::book(firm_id, case_id).await?;
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date();
    let monthly = book.is_kind(today, fee_billing::MONTHLY);
    let fixed = book.is_kind(today, fee_billing::FIXED);
    let open = book.open_cents() > 0;
    if !monthly && !fixed && book.first_month.is_none() && !open {
        return Ok(None);
    }
    let terms = book.current(today);
    Ok(Some(json!({
        "revision":book.revision,
        "kind":terms.map(|terms| terms.fee_kind.clone()),
        "amount_cents":terms.map(|terms| terms.amount_cents.to_string()),
        "agreed_month":book.terms.iter().map(|terms| Month::of(terms.effective_on)).min().map(Month::code),
        "first_month":book.first_month.map(Month::code),
        "last_month":book.last_month.map(Month::code),
        "pauses":pauses(&book),
        "billed_months":book.billed_months.union(&book.event_months).map(|month| month.code()).collect::<Vec<_>>(),
        "instalments":instalments(&book),
        "charged_before_cents":book.charged_before_cents.to_string(),
        "event_cents":book.event_fixed_cents.to_string(),
        "left_cents":fixed.then(|| book.left_to_plan(today).to_string()),
        "missing":book.missing(today),
    })))
}

fn pauses(book: &FeeBook) -> Vec<Value> {
    let view = |(from, to): &(Month, Option<Month>)| json!({"from_month":from.code(),"to_month":to.map(Month::code)});
    book.pauses.iter().map(view).collect()
}

fn instalments(book: &FeeBook) -> Vec<Value> {
    let view = |part: &fee_billing::Instalment| json!({"id":part.id,"due_on":part.due_on.to_string(),"amount_cents":part.amount_cents.to_string(),"billed":book.is_billed(part)});
    book.instalments.iter().map(view).collect()
}
