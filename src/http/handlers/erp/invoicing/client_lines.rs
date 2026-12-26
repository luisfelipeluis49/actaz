//! The lines of the client's invoice, with the case of each one masked as the firm and the case ask.
use crate::models::{LegalCase, SealedCaseView, User};
use crate::services::invoicing::GENERIC_SERVICE;
use crate::support::lenient_encrypted::LenientEncrypted;
use laravel::db;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// Who reads the invoice. It has the same lines for both, but a member may not see every case.
#[derive(Clone, Copy)]
pub(in crate::http::handlers) enum Reader<'a> {
    Member(&'a User),
    /// The client of the invoice, in the portal. No invoice with a case in secrecy gets there (ADR 0058).
    Client,
}

type ItemRow = (
    i64,
    String,
    LenientEncrypted<String>,
    i64,
    Option<i64>,
    Option<String>,
    String,
    bool,
    Option<i32>,
    Option<String>,
    Option<String>,
    Option<String>,
);

pub(super) async fn load_items(firm_id: i64, id: i64) -> laravel::Result<Vec<ItemRow>> {
    db::query!(
        "SELECT ii.id,ii.kind,ii.description,ii.amount_cents,ii.legal_case_id_snapshot,ii.case_number_snapshot,
          ii.billing_mode_snapshot,ii.mask_rates_snapshot,ii.minutes_snapshot,ii.worked_on_snapshot::text,
          COALESCE((SELECT rb.name FROM rate_bands rb WHERE rb.firm_id=ii.firm_id AND rb.code=ii.band_code_snapshot),
            ii.band_code_snapshot),ii.rate_cents_snapshot::text
         FROM invoice_items ii WHERE ii.firm_id={firm_id} AND ii.invoice_id={id} ORDER BY ii.id"
    )
    .select_as::<ItemRow>()
    .await
}

/// Builds the sorted client-facing lines and the visible total minutes.
pub(super) async fn collect_item_lines(
    reader: Reader<'_>,
    firm_id: i64,
    items: Vec<ItemRow>,
) -> laravel::Result<(Vec<Value>, i64)> {
    let mut lines = Vec::<(i64, Value)>::new();
    let mut cases = BTreeMap::<i64, ClientCaseItems>::new();
    let mut total_minutes = 0_i64;
    for item in items {
        if item.1 == "manual" {
            lines.push(manual_line(&item));
        } else if item.1 == "despesa" {
            lines.push(expense_line(reader, firm_id, &item).await?);
        } else if item.1 == "honorario" {
            lines.push(fee_line(reader, firm_id, &item).await?);
        } else {
            total_minutes += time_item(reader, firm_id, item, &mut lines, &mut cases).await?;
        }
    }
    for (_, group) in cases {
        push_case_group(group, &mut lines);
    }
    lines.sort_by_key(|line| line.0);
    Ok((lines.into_iter().map(|line| line.1).collect(), total_minutes))
}

/// What the client reads of an item, here, in the portal and in the PDF.
fn client_text(item: &ItemRow) -> String {
    item.2.for_client("invoice_items", item.0).unwrap_or_default()
}

fn manual_line(item: &ItemRow) -> (i64, Value) {
    (
        item.0,
        json!({
            "kind":"manual",
            "description":client_text(item),
            "minutes":null,
            "worked_on":null,
            "amount_cents":item.3.to_string(),
            "case_label":null,
            "masked":false,
            "band":null,
            "rate_cents":null
        }),
    )
}

async fn expense_line(reader: Reader<'_>, firm_id: i64, item: &ItemRow) -> laravel::Result<(i64, Value)> {
    let case_id = item.4.ok_or_else(|| laravel::abort(404))?;
    let (masked, label) = match reader {
        Reader::Member(user) => (expense_is_masked(user, firm_id, case_id).await?, item.5.clone()),
        Reader::Client => (false, case_number_only(firm_id, case_id, item.5.as_deref()).await?),
    };
    Ok((
        item.0,
        json!({
            "kind":"despesa","description":"Reembolso de despesas","minutes":null,"worked_on":null,
            "amount_cents":if masked { Value::Null } else { Value::String(item.3.to_string()) },
            "case_label":if masked { Some("Processo restrito") } else { label.as_deref() },"masked":masked,
            "band":null,"rate_cents":null
        }),
    ))
}

async fn expense_is_masked(user: &User, firm_id: i64, case_id: i64) -> laravel::Result<bool> {
    if !LegalCase::can_view_id(user.id, firm_id, Some(case_id)).await? {
        return Ok(true);
    }
    let case = LegalCase::find_visible(user.id, firm_id, case_id).await?;
    if case.is_sealed {
        SealedCaseView::record(user.id, &case, "invoice_client_view").await?;
    }
    Ok(case.is_sealed)
}

/// Older invoices kept the firm's own title of a case without a number beside an expense. The client reads a number or
/// nothing.
async fn case_number_only(firm_id: i64, case_id: i64, stored: Option<&str>) -> laravel::Result<Option<String>> {
    let number = db::query!("SELECT case_number FROM legal_cases WHERE firm_id={firm_id} AND id={case_id}")
        .scalar::<Option<String>>()
        .await?
        .flatten();
    Ok(number.filter(|number| Some(number.as_str()) == stored))
}

/// A month or an instalment of an agreed fee. Its text names no work, so only the case can be hidden.
async fn fee_line(reader: Reader<'_>, firm_id: i64, item: &ItemRow) -> laravel::Result<(i64, Value)> {
    let (case_label, visible) = case_visibility(reader, firm_id, item).await?;
    let amount = visible.then(|| item.3.to_string());
    let line = json!({
        "kind":"honorario","description":client_text(item),"minutes":null,"worked_on":null,
        "amount_cents":amount,"case_label":case_label,"masked":!visible,"band":null,"rate_cents":null
    });
    Ok((item.0, line))
}

/// Routes a time item into its case group (or a standalone line when it has no case).
/// Returns the minutes to add to the visible total.
async fn time_item(
    reader: Reader<'_>,
    firm_id: i64,
    item: ItemRow,
    lines: &mut Vec<(i64, Value)>,
    cases: &mut BTreeMap<i64, ClientCaseItems>,
) -> laravel::Result<i64> {
    let (case_label, visible) = case_visibility(reader, firm_id, &item).await?;
    let minutes = item.8.unwrap_or_default();
    if let Some(case_id) = item.4 {
        let group = cases.entry(case_id).or_insert_with(|| ClientCaseItems {
            case_label: case_label.clone(),
            visible,
            masked: item.7,
            billing_mode: item.6.clone(),
            lines: Vec::new(),
        });
        group.lines.push(ClientTimeItem {
            item_id: item.0,
            minutes,
            worked_on: item.9.clone(),
            amount_cents: item.3,
            band: item.10.clone(),
            rate_cents: item.11.clone(),
            text: client_text(&item),
        });
    } else {
        let line = json!({"kind":"tempo","description":client_text(&item),"minutes":minutes,
            "worked_on":item.9,"amount_cents":item.3.to_string(),"case_label":case_label,"masked":false,
            "band":item.10,"rate_cents":item.11});
        lines.push((item.0, line));
    }
    Ok(if visible { i64::from(minutes) } else { 0 })
}

/// The case as it is now: its label for the client, which a sealed case does not have, and whether this person may see
/// the case.
async fn case_visibility(reader: Reader<'_>, firm_id: i64, item: &ItemRow) -> laravel::Result<(Option<String>, bool)> {
    let (Reader::Member(user), Some(case_id)) = (reader, item.4) else {
        return Ok((item.5.clone(), true));
    };
    if !LegalCase::can_view_id(user.id, firm_id, Some(case_id)).await? {
        return Ok((Some("Processo restrito".to_owned()), false));
    }
    let case = LegalCase::find_visible(user.id, firm_id, case_id).await?;
    if case.is_sealed {
        SealedCaseView::record(user.id, &case, "invoice_client_view").await?;
        return Ok((Some("Processo restrito".to_owned()), true));
    }
    Ok((item.5.clone(), true))
}

fn push_case_group(group: ClientCaseItems, lines: &mut Vec<(i64, Value)>) {
    if !group.masked && group.visible {
        push_visible_case(group, lines);
    } else if group.visible
        && group.masked
        && group.billing_mode == "por_hora"
        && group
            .lines
            .iter()
            .filter_map(|line| line.rate_cents.as_ref())
            .collect::<BTreeSet<_>>()
            .len()
            > 1
    {
        push_band_subtotals(group, lines);
    } else {
        push_masked_summary(group, lines);
    }
}

fn push_visible_case(group: ClientCaseItems, lines: &mut Vec<(i64, Value)>) {
    for line in group.lines {
        let item = json!({
            "kind":"tempo",
            "description":line.text,
            "minutes":line.minutes,
            "worked_on":line.worked_on,
            "amount_cents":line.amount_cents.to_string(),
            "case_label":group.case_label,
            "masked":false,
            "band":line.band,
            "rate_cents":line.rate_cents
        });
        lines.push((line.item_id, item));
    }
}

#[derive(Default)]
struct Subtotal {
    minutes: i64,
    amount: i64,
    item_id: i64,
    texts: Vec<String>,
}

/// The different texts of a group of lines in one, or `fallback` when none of them says what was done.
fn one_text(texts: &[String], fallback: &str) -> String {
    let mut said = Vec::<&str>::new();
    for text in texts {
        if text != GENERIC_SERVICE && !said.contains(&text.as_str()) {
            said.push(text);
        }
    }
    if said.is_empty() {
        fallback.to_owned()
    } else {
        said.join("; ")
    }
}

/// Hourly case with several rates: one subtotal line per (band, rate) pair.
fn push_band_subtotals(group: ClientCaseItems, lines: &mut Vec<(i64, Value)>) {
    let mut subtotals = BTreeMap::<(String, i64), Subtotal>::new();
    for line in group.lines {
        let band = line.band.unwrap_or_else(|| "Faixa".to_owned());
        let rate = line
            .rate_cents
            .and_then(|value| value.parse::<i64>().ok())
            .unwrap_or_default();
        let subtotal = subtotals.entry((band, rate)).or_default();
        subtotal.minutes += i64::from(line.minutes);
        subtotal.amount += line.amount_cents;
        subtotal.item_id = line.item_id;
        subtotal.texts.push(line.text);
    }
    for ((band, rate), subtotal) in subtotals {
        lines.push((
            subtotal.item_id,
            json!({
                "kind":"subtotal",
                "description":one_text(&subtotal.texts, "Subtotal por faixa"),
                "minutes":subtotal.minutes,
                "worked_on":null,
                "amount_cents":subtotal.amount.to_string(),
                "case_label":group.case_label,
                "masked":true,
                "band":band,
                "rate_cents":rate.to_string()
            }),
        ));
    }
}

/// One summary line for a whole case; minutes are hidden when the case is not visible.
fn push_masked_summary(group: ClientCaseItems, lines: &mut Vec<(i64, Value)>) {
    let minutes = group.lines.iter().map(|line| i64::from(line.minutes)).sum::<i64>();
    let item_id = group.lines.first().map(|line| line.item_id).unwrap_or_default();
    // A person without access to the case does not read what was done in it.
    let texts = group.lines.into_iter().filter(|_| group.visible).map(|line| line.text);
    let description = one_text(&texts.collect::<Vec<_>>(), GENERIC_SERVICE);
    lines.push((
        item_id,
        json!({"kind":"tempo","description":description,
        "minutes":if group.visible { Value::from(minutes) } else { Value::Null },"worked_on":null,"amount_cents":null,
        "case_label":group.case_label,"masked":true,"band":null,"rate_cents":null}),
    ));
}

struct ClientCaseItems {
    case_label: Option<String>,
    visible: bool,
    masked: bool,
    billing_mode: String,
    lines: Vec<ClientTimeItem>,
}

struct ClientTimeItem {
    item_id: i64,
    minutes: i32,
    worked_on: Option<String>,
    amount_cents: i64,
    band: Option<String>,
    rate_cents: Option<String>,
    /// What the client reads of the work.
    text: String,
}
