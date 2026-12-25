use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, LegalCase, SealedCaseView, User};
use crate::services::invoicing::FeeKey;
use crate::services::{case_expenses, invoicing};
use laravel::auth::Authenticated;
use laravel::db;
use laravel::prelude::*;
use serde_json::Value;
use std::collections::BTreeMap;

use super::{PATH, field_error, value_i64, yes_or_no};

pub(super) async fn store_draft(
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let input: Value = request.parse()?;
    if input.get("client_is_company").is_some_and(|value| !value.is_null()) {
        user.authorize(FinancePolicy::administer_accounts, ctx.firm.id).await?;
    }
    let client_id = resolve_client(&ctx, &input).await?;
    let items = selected_items(&user, &ctx, client_id, &input).await?;
    let fields = draft_fields(&input)?;
    let draft = invoicing::NewDraft {
        client_id: items.client_id,
        time_entry_ids: &items.time,
        case_expense_ids: &items.expenses,
        fees: &items.fees,
        competence_month: &fields.month,
        public_body_payer: fields.public_body_payer,
        client_is_company: fields.client_is_company,
        client_is_simples_nacional: fields.client_is_simples_nacional,
        free_text: fields.free_text.filter(|text| !text.trim().is_empty()),
        created_by: user.id,
    };
    invoicing::create_draft_from(ctx.firm.id, draft).await?;
    Ok(Redirect::to(PATH))
}

#[laravel::input]
#[validate(authenticated)]
#[serde(deny_unknown_fields)]
pub(super) struct ClientSimplesInput {
    is_simples_nacional: bool,
}

pub(super) async fn update_client_simples(
    Authenticated(user): Authenticated<User>,
    Params(client_id): Params<i64>,
    Valid(input): Valid<ClientSimplesInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    invoicing::set_client_simples_nacional(ctx.firm.id, client_id, input.is_simples_nacional, user.id).await?;
    Ok(Redirect::back())
}

#[laravel::input]
#[validate(authenticated)]
#[serde(deny_unknown_fields)]
pub(super) struct PayerAnswersForm {
    /// See `ClientDetails::set_payer`.
    payer: String,
    /// `sim`, `nao`, or blank.
    csll_agreement: Option<String>,
    /// CNPJ of a client that has none yet. Blank keeps the stored one.
    document: Option<String>,
    /// `PayerView::revision` as the page showed it.
    revision: Option<String>,
}

pub(super) async fn update_payer_answers(
    Authenticated(user): Authenticated<User>,
    Params(client_id): Params<i64>,
    Valid(input): Valid<PayerAnswersForm>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let answers = invoicing::PayerAnswersInput {
        cnpj: input.document.as_deref(),
        payer: &input.payer,
        csll_agreement: yes_or_no("csll_agreement", input.csll_agreement.as_deref())?,
        revision: input.revision.as_deref(),
    };
    invoicing::set_payer_answers(ctx.firm.id, client_id, answers, user.id).await?;
    Ok(Redirect::back())
}

#[laravel::input]
#[validate(authenticated)]
#[serde(deny_unknown_fields)]
pub(super) struct TypedWithholdingInput {
    /// In reais, as typed. Empty clears it.
    typed_withheld_brl: Option<String>,
    /// What the page said that the amount stands for.
    typed_withheld_kind: Option<String>,
}

pub(super) async fn update_typed_withholding(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<TypedWithholdingInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let shown = input.typed_withheld_kind.as_deref();
    invoicing::set_typed_withholding(ctx.firm.id, id, input.typed_withheld_brl.as_deref(), shown, user.id).await?;
    Ok(Redirect::back())
}

struct SelectedItems {
    client_id: i64,
    time: Vec<i64>,
    expenses: Vec<i64>,
    fees: Vec<FeeKey>,
}

/// Resolves the selected time entries, expenses and agreed fees; a client and at least one item are required.
async fn selected_items(
    user: &User,
    ctx: &FirmContext,
    client_id: Option<i64>,
    input: &Value,
) -> laravel::Result<SelectedItems> {
    let raw_ids = input.get("time_entry_ids").and_then(Value::as_array).map(Vec::as_slice);
    let raw_expense_ids = input.get("expense_ids").and_then(Value::as_array).map(Vec::as_slice);
    let resolved = resolve_time_entries(user, ctx, client_id, raw_ids).await?;
    let resolved_expenses = resolve_expenses(user, ctx, client_id, raw_expense_ids).await?;
    let client_id = client_id.ok_or_else(|| field_error("client_id", "Selecione o cliente."))?;
    let bad_time = ("time_entry_ids", "Identificador de atividade inválido.");
    let time = check_queued_ids(user, ctx, raw_ids, &resolved, bad_time).await?;
    let bad_expense = ("expense_ids", "Identificador de despesa inválido.");
    let expenses = check_queued_ids(user, ctx, raw_expense_ids, &resolved_expenses, bad_expense).await?;
    let fees = selected_fees(user, ctx, input).await?;
    if time.is_empty() && expenses.is_empty() && fees.is_empty() {
        return Err(field_error(
            "time_entry_ids",
            "Selecione honorários, atividades ou despesas para faturar.",
        ));
    }
    Ok(SelectedItems {
        client_id,
        time,
        expenses,
        fees,
    })
}

/// The chosen months and instalments, each of a case that the person may see. The service checks the client.
async fn selected_fees(user: &User, ctx: &FirmContext, input: &Value) -> laravel::Result<Vec<FeeKey>> {
    let raw = input.get("fees").and_then(Value::as_array).map(Vec::as_slice);
    let mut fees = Vec::new();
    for code in raw.unwrap_or_default() {
        let fee = code.as_str().and_then(FeeKey::parse);
        let fee = fee.ok_or_else(|| field_error("fees", "Identificador de honorário inválido."))?;
        let case_id = invoicing::fee_case(ctx.firm.id, fee).await?;
        let case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
        if case.is_sealed {
            SealedCaseView::record(user.id, &case, "invoice_queue").await?;
        }
        fees.push(fee);
    }
    Ok(fees)
}

/// Returns the requested client id, checking that the contact is a client of this firm.
async fn resolve_client(ctx: &FirmContext, input: &Value) -> laravel::Result<Option<i64>> {
    let Some(client_id) = input.get("client_id").and_then(value_i64) else {
        return Ok(None);
    };
    let client = db::query!("SELECT contact_type FROM contacts WHERE firm_id={ctx.firm.id} AND id={client_id}")
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if client != "client" {
        return Err(laravel::abort(404));
    }
    Ok(Some(client_id))
}

/// Maps each requested time entry to its case, rejecting entries of another client or hidden cases.
async fn resolve_time_entries(
    user: &User,
    ctx: &FirmContext,
    client_id: Option<i64>,
    raw_ids: Option<&[Value]>,
) -> laravel::Result<BTreeMap<i64, i64>> {
    let mut resolved = BTreeMap::<i64, i64>::new();
    for raw in raw_ids.unwrap_or_default() {
        let Some(entry_id) = value_i64(raw) else { continue };
        let row=db::query!("SELECT te.legal_case_id,lc.contact_id FROM time_entries te JOIN legal_cases lc ON lc.firm_id=te.firm_id AND lc.id=te.legal_case_id
            WHERE te.firm_id={ctx.firm.id} AND te.id={entry_id}").select_one_as::<(i64,Option<i64>)>().await?.ok_or_else(||laravel::abort(404))?;
        if client_id.is_some_and(|client_id| row.1 != Some(client_id)) {
            return Err(laravel::abort(404));
        }
        if !LegalCase::can_view_id(user.id, ctx.firm.id, Some(row.0)).await? {
            return Err(laravel::abort(404));
        }
        resolved.insert(entry_id, row.0);
    }
    Ok(resolved)
}

/// Maps each requested expense to its case, rejecting expenses of another client or hidden cases.
async fn resolve_expenses(
    user: &User,
    ctx: &FirmContext,
    client_id: Option<i64>,
    raw_ids: Option<&[Value]>,
) -> laravel::Result<BTreeMap<i64, i64>> {
    let mut resolved = BTreeMap::<i64, i64>::new();
    for raw in raw_ids.unwrap_or_default() {
        let Some(expense_id) = value_i64(raw) else { continue };
        let expense = case_expenses::one(ctx.firm.id, expense_id).await?;
        let case_id = expense.legal_case_id.ok_or_else(|| laravel::abort(404))?;
        if client_id.is_some_and(|client_id| expense.contact_id != Some(client_id))
            || !LegalCase::can_view_id(user.id, ctx.firm.id, Some(case_id)).await?
        {
            return Err(laravel::abort(404));
        }
        resolved.insert(expense_id, case_id);
    }
    Ok(resolved)
}

/// Parses the requested ids in order and records a view on every sealed case they belong to.
async fn check_queued_ids(
    user: &User,
    ctx: &FirmContext,
    raw_ids: Option<&[Value]>,
    resolved: &BTreeMap<i64, i64>,
    (field, invalid_message): (&str, &str),
) -> laravel::Result<Vec<i64>> {
    let mut parsed = Vec::with_capacity(raw_ids.map_or(0, <[Value]>::len));
    for raw in raw_ids.unwrap_or_default() {
        let id = value_i64(raw).ok_or_else(|| field_error(field, invalid_message))?;
        let case_id = *resolved.get(&id).ok_or_else(|| laravel::abort(404))?;
        let case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
        if case.is_sealed {
            SealedCaseView::record(user.id, &case, "invoice_queue").await?;
        }
        parsed.push(id);
    }
    Ok(parsed)
}

/// Draft flags and free text, validated, plus the competence month (defaults to the current month).
struct DraftFields<'a> {
    client_is_company: Option<bool>,
    client_is_simples_nacional: Option<bool>,
    public_body_payer: bool,
    free_text: Option<&'a str>,
    month: String,
}

fn optional_bool(input: &Value, field: &str, message: &str) -> laravel::Result<Option<bool>> {
    match input.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(_) => Err(field_error(field, message)),
    }
}

fn draft_fields(input: &Value) -> laravel::Result<DraftFields<'_>> {
    let client_is_company = optional_bool(input, "client_is_company", "Informe pessoa física ou jurídica.")?;
    let client_is_simples_nacional = optional_bool(
        input,
        "client_is_simples_nacional",
        "Informe se o cliente é optante pelo Simples Nacional.",
    )?;
    let public_body_payer =
        optional_bool(input, "public_body_payer", "Informe se o pagador é órgão público.")?.unwrap_or(false);
    let free_text = match input.get("free_text") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) => Some(value.as_str()),
        Some(_) => return Err(field_error("free_text", "Informe um texto adicional válido.")),
    };
    let month = competence_month(input)?;
    Ok(DraftFields {
        client_is_company,
        client_is_simples_nacional,
        public_body_payer,
        free_text,
        month,
    })
}

/// The requested competence month, or the current one (`YYYY-MM-01`) when none is sent.
fn competence_month(input: &Value) -> laravel::Result<String> {
    let month = input
        .get("competence_month")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| {
            laravel::now()
                .in_tz("America/Sao_Paulo")
                .map(|d| format!("{}-01", &d.date().to_string()[..7]))
                .unwrap_or_default()
        });
    if input
        .get("competence_month")
        .is_some_and(|value| !value.is_null() && !value.is_string())
    {
        return Err(field_error("competence_month", "Informe uma competência válida."));
    }
    Ok(month)
}

pub(super) async fn destroy_draft(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    invoicing::delete_draft(ctx.firm.id, id, user.id).await?;
    Ok(Redirect::back())
}
