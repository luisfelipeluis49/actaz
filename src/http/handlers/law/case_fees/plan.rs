//! How a case bills its agreed fee: months or instalments (#519, ADR 0099).
use super::*;
use crate::services::fee_billing::{FeeBook, FixedBook, FixedFee, Hold, Month, PlanInput};
use laravel::time::civil::Date;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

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
    /// The versions of the replaced fixed fees of which a person gives up what has no instalment.
    given_up_rests: Option<Vec<i32>>,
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
        given_up_rests: form.given_up_rests.as_deref().unwrap_or_default(),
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
    let mut sources = book.source_views(today);
    fee_billing::name_other_clients(firm_id, sources.iter_mut().collect()).await?;
    let others = book.clients().into_iter().filter(|id| Some(*id) != book.client_id);
    let names = fee_billing::contact_names(firm_id, others.collect()).await?;
    // The months and the instalments can lack the same thing.
    let missing: BTreeSet<&str> = book.missing(today).into_iter().map(|(code, _)| code).collect();
    let unanswered = book.unanswered(today).map(|terms| terms.version);
    let earlier_fees = match unanswered {
        Some(version) => pages::standing_views(firm_id, case_id, Some(version)).await?,
        None => Vec::new(),
    };
    let mut plan = months(&book, today);
    plan.extend(fixed_fee(&book.fixed(today), &names));
    plan.extend(fields(json!({
        "revision":book.revision,
        "bills_instalments":book.bills_instalments(),
        "instalments":instalments(&book, today, &names),
        "missing":missing,
        "unanswered_version":unanswered,
        "earlier_fees":earlier_fees,
        "open_sources":sources,
    })));
    Ok(Some(Value::Object(plan)))
}

type Fields = serde_json::Map<String, Value>;

fn fields(view: Value) -> Fields {
    match view {
        Value::Object(fields) => fields,
        _ => Fields::new(),
    }
}

fn months(book: &FeeBook, today: Date) -> Fields {
    let agreed = book.agreed(today).monthly_cents;
    let pause = |(from, to): &(Month, Option<Month>)| json!({"from_month":from.code(),"to_month":to.map(Month::code)});
    fields(json!({
        "bills_months":book.bills_months(),
        "monthly_cents":(agreed > 0).then(|| agreed.to_string()),
        "agreed_month":book.agreed_month().map(Month::code),
        "first_month":book.first_month.map(Month::code),
        "last_month":book.last_month.map(Month::code),
        "closed_in":book.closed_in.map(Month::code),
        "pauses":book.pauses.iter().map(pause).collect::<Vec<_>>(),
        "billed_months":book.charged_months().iter().map(|month| month.code()).collect::<Vec<_>>(),
    }))
}

/// The names of the clients who agreed a fee and are not the client of the case now.
type Names = BTreeMap<i64, String>;

/// The fixed fee that the form plans, and what replaced ones left without an instalment.
fn fixed_fee(fixed: &FixedBook<'_>, names: &Names) -> Fields {
    let planned = fixed.planned();
    let cents = |of: &dyn Fn(&FixedFee) -> i64| planned.map_or(0, of).to_string();
    let rest = |fee: &FixedFee| json!({"version":fee.version,"amount_cents":fixed.unplanned_cents(fee).to_string(),"client":fee.client_id.and_then(|id| names.get(&id))});
    let rests = fixed.all().iter().filter(|fee| fixed.unplanned_cents(fee) > 0);
    let above = |fee: &FixedFee| {
        let client = fee.client_id.and_then(|id| names.get(&id));
        let cents = fixed.above_price(fee)?.to_string();
        Some(json!({"version":fee.version,"amount_cents":cents,"client":client}))
    };
    fields(json!({
        "fixed_cents":planned.map(|fee| fee.total_cents.to_string()),
        "fixed_client":planned.and_then(|fee| names.get(&fee.client_id?)),
        "left_cents":planned.map(|fee| fixed.left_cents(fee).to_string()),
        "charged_before_cents":cents(&|fee| fixed.charged_before(fee)),
        "billed_cents":cents(&|fee| fixed.billed_cents(fee)),
        "given_up_cents":cents(&|fee| fixed.given_up_cents(fee)),
        "kept_cents":cents(&|fee| fixed.kept_cents(fee)),
        "unplanned":rests.map(rest).collect::<Vec<_>>(),
        "above_price":fixed.all().iter().filter_map(above).collect::<Vec<_>>(),
    }))
}

fn instalments(book: &FeeBook, today: Date, names: &Names) -> Vec<Value> {
    let fixed = book.fixed(today);
    let hold = |part: &fee_billing::Instalment| match fixed.hold(part) {
        Hold::Open => "aberta",
        Hold::Earlier => "anterior",
        Hold::Charged => "cobrada",
    };
    let view = |part: &fee_billing::Instalment, hold: &str| json!({"id":part.id,"number":part.number,"total":part.total,"due_on":part.due_on.to_string(),"amount_cents":part.amount_cents.to_string(),"rest_cents":book.instalment_rest(part).to_string(),"client":part.client_id.and_then(|id| names.get(&id)),"hold":hold});
    let planned = book.instalments.iter().map(|part| view(part, hold(part)));
    planned
        .chain(book.given_up.iter().map(|part| view(part, "desistida")))
        .collect()
}
