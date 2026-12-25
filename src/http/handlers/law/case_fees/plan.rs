//! How a case bills its agreed fee: months or instalments (#519, ADR 0099).
use super::*;
use crate::services::fee_billing::{self, FeeBook, Hold, Month, PlanInput};
use serde_json::json;
use std::collections::BTreeSet;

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
    /// The open instalments that the page showed.
    open_instalments: Vec<i64>,
    instalments: Vec<InstalmentForm>,
    /// Instalments of an earlier fee that a person gives up.
    given_up: Option<Vec<i64>>,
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
        open_instalments: &form.open_instalments,
        instalments: typed_instalments(&form.instalments)?,
        given_up: form.given_up.as_deref().unwrap_or_default(),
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

/// What the page shows of the plan; `None` when no fee of the case was ever monthly or fixed.
pub(super) async fn plan_view(firm_id: i64, case_id: i64) -> laravel::Result<Option<Value>> {
    let book = fee_billing::book(firm_id, case_id).await?;
    if !book.asks_events() {
        return Ok(None);
    }
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date();
    let agreed = book.agreed(today);
    // The months and the instalments can lack the same thing.
    let missing: BTreeSet<&str> = book.missing(today).into_iter().map(|(code, _)| code).collect();
    Ok(Some(json!({
        "revision":book.revision,
        "bills_months":book.bills_months(),
        "bills_instalments":book.bills_instalments(),
        "monthly_cents":(agreed.monthly_cents > 0).then(|| agreed.monthly_cents.to_string()),
        "fixed_cents":agreed.fixed.then(|| agreed.fixed_cents.to_string()),
        "agreed_month":book.agreed_month().map(Month::code),
        "first_month":book.first_month.map(Month::code),
        "last_month":book.last_month.map(Month::code),
        "closed_in":book.closed_in.map(Month::code),
        "pauses":pauses(&book),
        "billed_months":book.charged_months().iter().map(|month| month.code()).collect::<Vec<_>>(),
        "instalments":instalments(&book, today),
        "charged_before_cents":book.charged_before(today).to_string(),
        "billed_cents":book.billed_cents(today).to_string(),
        "left_cents":agreed.fixed.then(|| book.left_to_plan(today).to_string()),
        "kept_cents":book.kept_cents(today).to_string(),
        "missing":missing,
        "unanswered_version":book.unanswered(today).map(|terms| terms.version),
        "open_sources":book.source_views(today),
    })))
}

fn pauses(book: &FeeBook) -> Vec<Value> {
    let view = |(from, to): &(Month, Option<Month>)| json!({"from_month":from.code(),"to_month":to.map(Month::code)});
    book.pauses.iter().map(view).collect()
}

fn instalments(book: &FeeBook, today: laravel::time::civil::Date) -> Vec<Value> {
    let hold = |part: &fee_billing::Instalment| match book.hold(part, today) {
        Hold::Open => "aberta",
        Hold::Earlier => "anterior",
        Hold::Charged => "cobrada",
    };
    let view = |part: &fee_billing::Instalment| json!({"id":part.id,"number":part.number,"total":part.total,"due_on":part.due_on.to_string(),"amount_cents":part.amount_cents.to_string(),"rest_cents":book.instalment_rest(part).to_string(),"hold":hold(part)});
    book.instalments.iter().map(view).collect()
}
