use std::collections::{HashMap, HashSet};

use serde::Serialize;
use serde_json::Value;

use super::titles::mask_titles;
use super::*;
use crate::models::{LegalCase, LegalCasePolicy, SealedCaseView, User};
use crate::services::{case_billing, crm_funnel::field_error, finance};

/// Serialized, it is what the page's controls show as chosen.
#[derive(Serialize)]
pub(super) struct TitleFilters {
    #[serde(skip)]
    kind: Option<String>,
    pub(super) status: Option<String>,
    pub(super) overdue: Option<bool>,
    pub(super) due_from: Option<String>,
    pub(super) due_until: Option<String>,
    pub(super) category_id: Option<i64>,
    pub(super) contact_id: Option<i64>,
    pub(super) legal_case_id: Option<i64>,
    /// Only the titles the cash forecast counts.
    pub(super) forecast: Option<bool>,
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
    forecast: Option<Value>,
}

pub(super) async fn title_filters(request: &Request, firm_id: i64) -> laravel::Result<(String, TitleFilters)> {
    let raw: TitleFilterTargets = request.query().await?;
    let (category_id, contact_id) = filter_target_ids(firm_id, &raw).await?;
    let legal_case_id = case_filter_id(&raw)?;
    let kind = raw_filter_text(raw.kind.as_ref(), "kind")?;
    let status = raw_filter_text(raw.status.as_ref(), "status")?;
    let due_from = raw_filter_text(raw.due_from.as_ref(), "due_from")?;
    let due_until = raw_filter_text(raw.due_until.as_ref(), "due_until")?;
    let overdue = parse_flag(
        raw.overdue.as_ref(),
        "overdue",
        "Selecione um filtro de vencimento válido.",
    )?;
    let forecast = parse_flag(
        raw.forecast.as_ref(),
        "forecast",
        "Selecione um filtro de previsão válido.",
    )?;
    let filters = TitleFilters {
        kind,
        status,
        overdue,
        due_from,
        due_until,
        category_id,
        contact_id,
        legal_case_id,
        forecast,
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

fn parse_flag(value: Option<&Value>, field: &str, message: &str) -> laravel::Result<Option<bool>> {
    match raw_filter_text(value, field)?.as_deref() {
        None => Ok(None),
        Some("true") => Ok(Some(true)),
        Some("false") => Ok(Some(false)),
        Some(_) => Err(field_error(field, message)),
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

/// The titles the filters keep, as this user may read them, and the filtered case's name.
pub(super) async fn filtered_titles(
    user: &User,
    firm_id: i64,
    kind: &str,
    filters: &TitleFilters,
) -> laravel::Result<(Vec<finance::FinanceTitle>, Option<String>)> {
    let (mut titles, case_label) = match filters.legal_case_id {
        Some(case_id) => titles_of_case(user, firm_id, kind, case_id).await?,
        None => (finance::titles(firm_id, kind).await?, None),
    };
    mask_titles(user, firm_id, &mut titles).await?;
    apply_title_filters(&mut titles, filters);
    if filters.forecast == Some(true) {
        keep_forecast(firm_id, &mut titles).await?;
    }
    Ok((titles, case_label))
}

/// The titles that are wholly or partly the case's and touch no case the user may not open: a total over a
/// shared title, less this case's part, would tell the hidden case's. A hidden or unknown case has none, and
/// nothing is read for it.
async fn titles_of_case(
    user: &User,
    firm_id: i64,
    kind: &str,
    case_id: i64,
) -> laravel::Result<(Vec<finance::FinanceTitle>, Option<String>)> {
    let Some(label) = case_label(user, firm_id, case_id).await? else {
        return Ok((Vec::new(), None));
    };
    let ids = openable_titles(user, firm_id, case_id).await?;
    Ok((finance::titles_by_id(firm_id, kind, ids).await?, Some(label)))
}

/// The ids of the case's titles whose every case the user may open.
async fn openable_titles(user: &User, firm_id: i64, case_id: i64) -> laravel::Result<Vec<i64>> {
    let touches = case_billing::titles_touching(firm_id, case_id).await?;
    if touches.is_empty() {
        return Ok(Vec::new());
    }
    let cases: Vec<i64> = touches.iter().map(|(_, case)| *case).collect();
    let open: HashSet<i64> = LegalCase::query()
        .filter(LegalCase::disclosure_visibility(user.id, firm_id) & LegalCase::id.is_in(cases))
        .get()
        .await?
        .into_iter()
        .map(|case| case.id)
        .collect();
    let mut titles: HashMap<i64, bool> = HashMap::new();
    for (title, case) in touches {
        *titles.entry(title).or_insert(true) &= open.contains(&case);
    }
    Ok(titles
        .into_iter()
        .filter_map(|(title, all)| all.then_some(title))
        .collect())
}

/// Keeps the titles the cash forecast counts, by the forecast's own rule.
async fn keep_forecast(firm_id: i64, titles: &mut Vec<finance::FinanceTitle>) -> laravel::Result<()> {
    let natures: HashMap<i64, String> = finance::categories(firm_id)
        .await?
        .into_iter()
        .map(|category| (category.id, category.nature))
        .collect();
    titles.retain(|title| {
        let nature = natures.get(&title.category_id);
        nature.is_some_and(|nature| finance::in_forecast(nature))
    });
    Ok(())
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
