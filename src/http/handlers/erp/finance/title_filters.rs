use serde_json::Value;

use super::titles::masked_titles;
use super::*;
use crate::models::{LegalCase, LegalCasePolicy, SealedCaseView, User};
use crate::services::{case_billing, crm_funnel::field_error, finance};

pub(super) struct TitleFilters {
    kind: Option<String>,
    pub(super) status: Option<String>,
    pub(super) overdue: Option<bool>,
    pub(super) due_from: Option<String>,
    pub(super) due_until: Option<String>,
    pub(super) category_id: Option<i64>,
    pub(super) contact_id: Option<i64>,
    pub(super) legal_case_id: Option<i64>,
}

#[laravel::query]
struct TitleFilterTargets {
    kind: Option<Value>,
    status: Option<Value>,
    overdue: Option<Value>,
    due_from: Option<Value>,
    due_until: Option<Value>,
    category_id: Option<Value>,
    contact_id: Option<Value>,
    legal_case_id: Option<Value>,
}

pub(super) async fn title_filters(request: &Request, firm_id: i64) -> laravel::Result<(String, TitleFilters)> {
    let raw: TitleFilterTargets = request.query().await?;
    let (category_id, contact_id) = filter_target_ids(firm_id, &raw).await?;
    let legal_case_id = case_filter_id(&raw)?;
    let kind = raw_filter_text(raw.kind.as_ref(), "kind")?;
    let status = raw_filter_text(raw.status.as_ref(), "status")?;
    let due_from = raw_filter_text(raw.due_from.as_ref(), "due_from")?;
    let due_until = raw_filter_text(raw.due_until.as_ref(), "due_until")?;
    let overdue = parse_overdue_filter(raw.overdue.as_ref())?;
    let filters = TitleFilters {
        kind,
        status,
        overdue,
        due_from,
        due_until,
        category_id,
        contact_id,
        legal_case_id,
    };
    let kind = filters.kind.as_deref().unwrap_or("pagar");
    if !["pagar", "receber"].contains(&kind) {
        return Err(field_error("kind", "Selecione contas a pagar ou a receber."));
    }
    validate_title_filters(&filters)?;
    Ok((kind.to_owned(), filters))
}

/// Category and contact filters must reference existing rows of this firm.
async fn filter_target_ids(firm_id: i64, raw: &TitleFilterTargets) -> laravel::Result<(Option<i64>, Option<i64>)> {
    let category_id = target_id(raw.category_id.as_ref());
    let contact_id = target_id(raw.contact_id.as_ref());
    if let Some(id) = category_id {
        ensure_exists(firm_id, "finance_categories", id).await?;
    }
    if let Some(id) = contact_id {
        ensure_exists(firm_id, "contacts", id).await?;
    }
    if raw_target_is_present(raw.category_id.as_ref()) && category_id.is_none() {
        return Err(field_error("category_id", "Informe uma categoria válida."));
    }
    if raw_target_is_present(raw.contact_id.as_ref()) && contact_id.is_none() {
        return Err(field_error("contact_id", "Informe um contato válido."));
    }
    Ok((category_id, contact_id))
}

/// Not checked for existence here: an unknown case and a hidden one must get the same answer.
fn case_filter_id(raw: &TitleFilterTargets) -> laravel::Result<Option<i64>> {
    let id = target_id(raw.legal_case_id.as_ref());
    if raw_target_is_present(raw.legal_case_id.as_ref()) && id.is_none() {
        return Err(field_error("legal_case_id", "Informe um processo válido."));
    }
    Ok(id)
}

fn parse_overdue_filter(value: Option<&Value>) -> laravel::Result<Option<bool>> {
    match raw_filter_text(value, "overdue")?.as_deref() {
        None => Ok(None),
        Some("true") => Ok(Some(true)),
        Some("false") => Ok(Some(false)),
        Some(_) => Err(field_error("overdue", "Selecione um filtro de vencimento válido.")),
    }
}

fn raw_filter_text(value: Option<&Value>, field: &str) -> laravel::Result<Option<String>> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) if value.is_empty() => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        _ => Err(field_error(field, "Informe um valor válido para este filtro.")),
    }
}

fn raw_target_is_present(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::String(value)) => !value.is_empty(),
        Some(_) => true,
    }
}

fn validate_title_filters(filters: &TitleFilters) -> laravel::Result<()> {
    if filters
        .status
        .as_deref()
        .is_some_and(|value| !["aberto", "parcial", "quitado", "cancelado"].contains(&value))
        || filters.due_from.as_deref().is_some_and(|value| !valid_date(value))
        || filters.due_until.as_deref().is_some_and(|value| !valid_date(value))
        || filters
            .due_from
            .as_ref()
            .zip(filters.due_until.as_ref())
            .is_some_and(|(from, until)| from > until)
    {
        return Err(field_error("due_from", "Confira os filtros de vencimento."));
    }
    Ok(())
}

/// The titles the filters keep, as this user may read them, and the filtered case's name. A case filter
/// keeps the titles that are wholly or partly the case's; for a case the user may not open it keeps none.
pub(super) async fn filtered_titles(
    user: &User,
    firm_id: i64,
    kind: &str,
    filters: &TitleFilters,
) -> laravel::Result<(Vec<finance::FinanceTitle>, Option<String>)> {
    let mut titles = masked_titles(user, firm_id, kind).await?;
    apply_title_filters(&mut titles, filters);
    let Some(case_id) = filters.legal_case_id else {
        return Ok((titles, None));
    };
    let Some(label) = case_label(user, firm_id, case_id).await? else {
        return Ok((Vec::new(), None));
    };
    let shared = case_billing::case_title_ids(firm_id, case_id).await?;
    titles.retain(|title| title.legal_case_id == Some(case_id) || shared.contains(&title.id));
    Ok((titles, Some(label)))
}

/// The case's name for a user who may open it, by the same rules that mask a title's row.
async fn case_label(user: &User, firm_id: i64, case_id: i64) -> laravel::Result<Option<String>> {
    if !LegalCase::can_view_id(user.id, firm_id, Some(case_id)).await? {
        return Ok(None);
    }
    let case = LegalCase::query()
        .filter(LegalCase::firm_id.eq(firm_id) & LegalCase::id.eq(case_id))
        .first()
        .await?;
    let Some(case) = case else { return Ok(None) };
    if !LegalCasePolicy::view(user, &case).await {
        return Ok(None);
    }
    SealedCaseView::record(user.id, &case, "finance_title").await?;
    let text = case.text();
    Ok(Some(text.case_number.unwrap_or(text.title)))
}

fn apply_title_filters(titles: &mut Vec<finance::FinanceTitle>, filters: &TitleFilters) {
    titles.retain(|title| {
        filters.status.as_deref().is_none_or(|status| title.status == status)
            && filters.overdue.is_none_or(|overdue| title.overdue == overdue)
            && filters
                .due_from
                .as_deref()
                .is_none_or(|from| title.due_on.as_str() >= from)
            && filters
                .due_until
                .as_deref()
                .is_none_or(|until| title.due_on.as_str() <= until)
            && filters.category_id.is_none_or(|category| title.category_id == category)
            && filters
                .contact_id
                .is_none_or(|contact| title.contact_id == Some(contact))
    });
}
