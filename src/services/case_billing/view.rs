//! The list the page shows: filtered, ordered, totalled and cut into pages.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use serde::Serialize;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use super::{CasePosition, Figures, Positions};
use crate::services::case_fees::CurrentTerms;

pub const PAGE_SIZE: usize = 50;

#[derive(Debug, Default)]
pub struct Filters {
    pub client_id: Option<i64>,
    /// Only what has something to bill.
    pub pending: bool,
    pub search: String,
}

/// Cents as text, as the other finance pages receive them. Unbilled figures are absent for who may not see them.
#[derive(Serialize)]
pub struct Amounts {
    minutes: Option<i64>,
    time_cents: Option<String>,
    expense_cents: Option<String>,
    invoiced_cents: String,
    received_cents: String,
    open_cents: String,
}

#[derive(Serialize)]
pub struct Terms {
    kind: String,
    amount_cents: Option<String>,
    success_bps: Option<i32>,
    minimum_cents: Option<String>,
}

#[derive(Serialize)]
pub struct Line {
    case_id: i64,
    title: String,
    case_number: Option<String>,
    client_id: Option<i64>,
    client_name: Option<String>,
    terms: Option<Terms>,
    figures: Amounts,
}

/// The sum of cases shown only as "Processo restrito": no id, title, number, client or fee terms.
#[derive(Serialize)]
pub struct Restricted {
    count: usize,
    figures: Amounts,
}

#[derive(Serialize)]
pub struct Client {
    id: i64,
    name: String,
}

#[derive(Serialize)]
pub struct Listing {
    rows: Vec<Line>,
    restricted: Option<Restricted>,
    /// Receivables without a case.
    unassigned: Option<Amounts>,
    totals: Amounts,
    /// Fixed fees agreed on the listed cases; monthly, success and hourly terms are not added to them.
    fixed_fees_cents: String,
    case_count: usize,
    page: usize,
    last_page: usize,
    clients: Vec<Client>,
}

pub fn listing(positions: Positions, filters: &Filters, page: usize, unbilled: bool) -> Listing {
    let clients = clients_of(&positions.cases);
    let mut cases: Vec<CasePosition> = positions
        .cases
        .into_iter()
        .filter(|case| keeps(filters, case))
        .collect();
    cases.sort_by_cached_key(order_of);
    let hidden = restricted_of(filters, positions.restricted_count, positions.restricted);
    let unassigned = unassigned_of(filters, &positions.unassigned);
    let totals = totals_of(&cases, hidden.map(|(_, figures)| figures), unassigned);
    let fixed_fees_cents = fixed_fees(&cases).to_string();
    let case_count = cases.len();
    let last_page = case_count.div_ceil(PAGE_SIZE).max(1);
    let page = page.clamp(1, last_page);
    let rows = cases.into_iter().skip((page - 1) * PAGE_SIZE).take(PAGE_SIZE);
    Listing {
        rows: rows.map(|case| line(case, unbilled)).collect(),
        restricted: hidden.map(|(count, figures)| Restricted {
            count,
            figures: Amounts {
                minutes: None,
                ..amounts(&figures, unbilled)
            },
        }),
        unassigned: unassigned.map(|figures| amounts(&figures, unbilled)),
        totals: amounts(&totals, unbilled),
        fixed_fees_cents,
        case_count,
        page,
        last_page,
        clients,
    }
}

fn keeps(filters: &Filters, case: &CasePosition) -> bool {
    let search = fold(&filters.search);
    let found = || {
        [Some(&case.title), case.case_number.as_ref(), case.client_name.as_ref()]
            .into_iter()
            .flatten()
            .any(|text| fold(text).contains(&search))
    };
    filters.client_id.is_none_or(|id| case.client_id == Some(id))
        && (!filters.pending || case.figures.to_bill_cents() > 0)
        && (search.is_empty() || found())
}

/// What there is to bill first, then what is owed, then what was billed, then by name.
fn order_of(case: &CasePosition) -> (Reverse<i64>, Reverse<i64>, Reverse<i64>, String, i64) {
    (
        Reverse(case.figures.to_bill_cents()),
        Reverse(case.figures.open_cents),
        Reverse(case.figures.invoiced_cents),
        fold(&case.title),
        case.case_id,
    )
}

/// Restricted work is shown only in the unfiltered list. A client or a search would say whose the amounts
/// are; "only with something to bill" cannot be applied case by case, as the difference would reveal one.
fn restricted_of(filters: &Filters, count: usize, figures: Figures) -> Option<(usize, Figures)> {
    let unfiltered = filters.client_id.is_none() && !filters.pending && filters.search.trim().is_empty();
    (count > 0 && unfiltered).then_some((count, figures))
}

/// Receivables without a case have nothing to bill and no text to search.
fn unassigned_of(filters: &Filters, by_client: &BTreeMap<Option<i64>, Figures>) -> Option<Figures> {
    if filters.pending || !filters.search.trim().is_empty() {
        return None;
    }
    let mut sum = None::<Figures>;
    for (client, figures) in by_client {
        if filters.client_id.is_none_or(|id| *client == Some(id)) {
            sum.get_or_insert_default().add(figures);
        }
    }
    sum
}

fn totals_of(cases: &[CasePosition], restricted: Option<Figures>, unassigned: Option<Figures>) -> Figures {
    let mut totals = Figures::default();
    cases.iter().for_each(|case| totals.add(&case.figures));
    [restricted, unassigned]
        .iter()
        .flatten()
        .for_each(|figures| totals.add(figures));
    totals
}

fn fixed_fees(cases: &[CasePosition]) -> i128 {
    cases
        .iter()
        .filter_map(|case| case.terms.as_ref())
        .filter(|terms| terms.fee_kind == "contratual_fixo")
        .filter_map(|terms| terms.amount_cents)
        .map(i128::from)
        .sum()
}

/// The clients of the cases the viewer may see, by name.
fn clients_of(cases: &[CasePosition]) -> Vec<Client> {
    let mut clients: Vec<Client> = cases
        .iter()
        .filter_map(|case| Some((case.client_id?, case.client_name.clone()?)))
        .collect::<BTreeMap<_, _>>()
        .into_iter()
        .map(|(id, name)| Client { id, name })
        .collect();
    clients.sort_by_cached_key(|client| fold(&client.name));
    clients
}

fn line(case: CasePosition, unbilled: bool) -> Line {
    Line {
        case_id: case.case_id,
        title: case.title,
        case_number: case.case_number,
        client_id: case.client_id,
        client_name: case.client_name,
        terms: case.terms.map(terms_of),
        figures: amounts(&case.figures, unbilled),
    }
}

fn terms_of(terms: CurrentTerms) -> Terms {
    Terms {
        kind: terms.fee_kind,
        amount_cents: terms.amount_cents.map(|value| value.to_string()),
        success_bps: terms.success_bps,
        minimum_cents: terms.minimum_cents.map(|value| value.to_string()),
    }
}

fn amounts(figures: &Figures, unbilled: bool) -> Amounts {
    Amounts {
        minutes: unbilled.then_some(figures.minutes),
        time_cents: unbilled.then(|| figures.time_cents.to_string()),
        expense_cents: unbilled.then(|| figures.expense_cents.to_string()),
        invoiced_cents: figures.invoiced_cents.to_string(),
        received_cents: figures.received_cents.to_string(),
        open_cents: figures.open_cents.to_string(),
    }
}

/// Lower case without accents, so "joao" finds "João".
fn fold(text: &str) -> String {
    text.trim()
        .nfkd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .collect()
}
