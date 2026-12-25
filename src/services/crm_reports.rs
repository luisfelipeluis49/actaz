//! CRM conversion reports (#38, ADR 0033). Administrators only (rule 15). Every count is firm-scoped and bucketed
//! by the opportunity's creation month (America/Sao_Paulo). Live opportunities and the `crm_funnel_aggregates` rows
//! that retention wrote for erased ones are combined. Output holds counts, enum keys and member names only.

use laravel::db::{self, query};
use laravel::time::civil::{self, Date};
use laravel::validation::InvalidInput;
use serde::Serialize;

use crate::models::opportunity::{LOSS_REASONS, PRACTICE_AREAS};
use crate::support::pseudonym::readable_name;

/// Filter months are inclusive and capped at this span.
pub const MAX_MONTHS: i32 = 36;
/// Without `de`, the report covers this many months ending at `ate` (the current month by default).
pub const DEFAULT_MONTHS: i32 = 12;
/// Source channels accepted by the `canal` filter; these match `contacts.source`.
pub const CHANNELS: [&str; 5] = ["manual", "website_form", "website_chatbot", "whatsapp", "client_portal"];

/// Raw query-string values. Blank values arrive as `None` (ConvertEmptyStringsToNull).
#[laravel::query]
pub struct RawFilters {
    pub de: Option<String>,
    pub ate: Option<String>,
    pub area: Option<String>,
    pub canal: Option<String>,
}

/// Validated filters. `from` and `to` are the first days of the inclusive month range.
#[derive(Clone, Debug)]
pub struct Filters {
    pub from: Date,
    pub to: Date,
    pub area: Option<String>,
    pub channel: Option<String>,
}

impl Filters {
    pub fn de(&self) -> String {
        month_label(self.from)
    }

    pub fn ate(&self) -> String {
        month_label(self.to)
    }
}

/// Counts for one dimension. `open` is only ever set for live opportunities.
#[derive(Default, Clone, Copy, Debug, Serialize)]
pub struct Counts {
    pub created: i64,
    pub won: i64,
    pub lost: i64,
    pub open: i64,
}

#[derive(Serialize)]
pub struct Totals {
    pub created: i64,
    pub won: i64,
    pub lost: i64,
    pub open: i64,
    pub conversion_bp: Option<i64>,
}

#[derive(Serialize)]
pub struct MonthRow {
    pub month: String,
    pub created: i64,
    pub won: i64,
    pub lost: i64,
}

#[derive(Serialize)]
pub struct AreaRow {
    pub area: String,
    pub created: i64,
    pub won: i64,
    pub lost: i64,
    pub conversion_bp: Option<i64>,
}

#[derive(Serialize)]
pub struct LossReasonRow {
    pub loss_reason: String,
    pub count: i64,
}

/// `kind` is `member` (name set), `unassigned`, or `removed` (the member no longer belongs to the firm).
#[derive(Serialize)]
pub struct LawyerRow {
    pub kind: &'static str,
    pub name: Option<String>,
    pub won: i64,
    pub lost: i64,
    pub conversion_bp: Option<i64>,
}

#[derive(Serialize)]
pub struct ChannelRow {
    /// `None` when the contact has no source.
    pub channel: Option<String>,
    pub created: i64,
    pub won: i64,
    pub lost: i64,
    pub conversion_bp: Option<i64>,
}

#[derive(Serialize)]
pub struct Summary {
    pub totals: Totals,
    pub by_month: Vec<MonthRow>,
    pub by_area: Vec<AreaRow>,
    pub by_loss_reason: Vec<LossReasonRow>,
    pub by_lawyer: Vec<LawyerRow>,
    pub by_channel: Vec<ChannelRow>,
}

/// Conversion in basis points, half up: `won / (won + lost)`. `None` when there is no outcome yet.
pub fn conversion_bp(won: i64, lost: i64) -> Option<i64> {
    let decided = won + lost;
    (decided > 0).then(|| (2 * won * 10_000 + decided) / (2 * decided))
}

/// Parses and validates the filters. Errors are keyed by field and carry pt-BR messages.
pub fn parse_filters(raw: &RawFilters, current_month: Date) -> Result<Filters, InvalidInput> {
    let mut errors = InvalidInput::new();
    let (from, to) = parse_months(raw, current_month, &mut errors);
    let area = pick(
        raw.area.as_deref(),
        &PRACTICE_AREAS,
        ("area", "Selecione uma área de atuação válida."),
        &mut errors,
    );
    let channel = pick(
        raw.canal.as_deref(),
        &CHANNELS,
        ("canal", "Selecione uma origem válida."),
        &mut errors,
    );
    if !errors.is_empty() {
        return Err(errors);
    }
    Ok(Filters {
        from,
        to,
        area,
        channel,
    })
}

/// The `(from, to)` months; a bad value is reported and replaced by its default so the span check can still run.
fn parse_months(raw: &RawFilters, current_month: Date, errors: &mut InvalidInput) -> (Date, Date) {
    let mut months_valid = true;
    let to = match raw.ate.as_deref() {
        None => current_month,
        Some(value) => parse_month(value).unwrap_or_else(|| {
            errors.add("ate", "Informe o mês final no formato AAAA-MM.");
            months_valid = false;
            current_month
        }),
    };
    let from = match raw.de.as_deref() {
        None => add_months(to, 1 - DEFAULT_MONTHS),
        Some(value) => parse_month(value).unwrap_or_else(|| {
            errors.add("de", "Informe o mês inicial no formato AAAA-MM.");
            months_valid = false;
            to
        }),
    };
    // The span only means something when both months parsed.
    if months_valid {
        let span = month_index(to) - month_index(from) + 1;
        if span < 1 {
            errors.add("ate", "O mês final deve ser igual ou posterior ao mês inicial.");
        } else if span > MAX_MONTHS {
            errors.add("de", "Escolha um período de até 36 meses.");
        }
    }
    (from, to)
}

/// `value` when it is one of `allowed`; otherwise the error is reported under `field`.
fn pick(
    value: Option<&str>,
    allowed: &[&str],
    (field, message): (&str, &str),
    errors: &mut InvalidInput,
) -> Option<String> {
    let value = value?;
    if allowed.contains(&value) {
        return Some(value.to_owned());
    }
    errors.add(field, message);
    None
}

/// The current month in America/Sao_Paulo, the default `ate`.
pub fn current_month() -> laravel::Result<Date> {
    let today = crate::services::retention::today()?;
    Ok(civil::date(today.year(), today.month(), 1))
}

#[derive(db::FromRow)]
struct ReportRow {
    period_month: Date,
    practice_area: String,
    source_channel: Option<String>,
    status: String,
    loss_reason: Option<String>,
    assignee_membership_id: Option<i64>,
    count: i64,
}

#[derive(db::FromRow)]
struct MemberRow {
    id: i64,
    name: String,
}

/// Live opportunities plus the retained aggregates for one firm and filter set. Both sources share the bucket
/// expression (creation month in America/Sao_Paulo), so an erased opportunity keeps its original month.
pub async fn summary(firm_id: i64, filters: &Filters) -> laravel::Result<Summary> {
    let rows = query!(
        "SELECT period_month, practice_area, source_channel, status, loss_reason, assignee_membership_id,
                sum(n)::bigint AS count
         FROM (
            SELECT (date_trunc('month', o.created_at AT TIME ZONE 'America/Sao_Paulo'))::date AS period_month,
                   o.practice_area, c.source AS source_channel, o.status, o.loss_reason,
                   o.responsible_member_id AS assignee_membership_id, count(*)::bigint AS n
            FROM opportunities o JOIN contacts c ON c.firm_id = o.firm_id AND c.id = o.contact_id
            WHERE o.firm_id = {firm_id}
              AND o.created_at >= ({filters.from}::date::timestamp AT TIME ZONE 'America/Sao_Paulo')
              AND o.created_at < (({filters.to}::date + INTERVAL '1 month')::timestamp AT TIME ZONE 'America/Sao_Paulo')
            GROUP BY 1, 2, 3, 4, 5, 6
            UNION ALL
            SELECT period_month, practice_area, source_channel, outcome, loss_reason, assignee_membership_id, count
            FROM crm_funnel_aggregates
            WHERE firm_id = {firm_id}
         ) AS rows
         WHERE period_month BETWEEN {filters.from} AND {filters.to}
           AND ({filters.area}::text IS NULL OR practice_area = {filters.area})
           AND ({filters.channel}::text IS NULL OR source_channel = {filters.channel})
         GROUP BY period_month, practice_area, source_channel, status, loss_reason, assignee_membership_id"
    )
    .select_as::<ReportRow>()
    .await?;
    let mut members =
        query!("SELECT fu.id, u.name FROM firm_user fu JOIN users u ON u.id = fu.user_id WHERE fu.firm_id = {firm_id}")
            .select_as::<MemberRow>()
            .await?;
    for member in &mut members {
        member.name = readable_name(&member.name);
    }
    Ok(fold(filters, &rows, &members))
}

/// The running totals of one report while its rows are folded in.
struct Tally {
    months: Vec<Date>,
    total: Counts,
    by_month: Vec<Counts>,
    by_area: Vec<Counts>,
    by_reason: Vec<i64>,
    by_lawyer: Vec<(Option<i64>, Counts)>,
    /// Counts of every membership that no longer belongs to the firm, reported as one "removed" row.
    removed: Option<Counts>,
    by_channel: Vec<(Option<String>, Counts)>,
}

fn fold(filters: &Filters, rows: &[ReportRow], members: &[MemberRow]) -> Summary {
    let months = month_range(filters.from, filters.to);
    let mut tally = Tally {
        total: Counts::default(),
        by_month: vec![Counts::default(); months.len()],
        by_area: vec![Counts::default(); PRACTICE_AREAS.len()],
        by_reason: vec![0_i64; LOSS_REASONS.len()],
        by_lawyer: Vec::new(),
        removed: None,
        by_channel: Vec::new(),
        months,
    };
    for row in rows {
        tally.add_row(row, members);
    }
    tally.into_summary(members)
}

impl Tally {
    fn add_row(&mut self, row: &ReportRow, members: &[MemberRow]) {
        let counts = Counts {
            created: row.count,
            won: i64::from(row.status == "won") * row.count,
            lost: i64::from(row.status == "lost") * row.count,
            open: i64::from(row.status == "open") * row.count,
        };
        add(&mut self.total, counts);
        if let Some(index) = self.months.iter().position(|month| *month == row.period_month) {
            add(&mut self.by_month[index], counts);
        }
        if let Some(index) = PRACTICE_AREAS.iter().position(|area| *area == row.practice_area) {
            add(&mut self.by_area[index], counts);
        }
        if counts.lost > 0
            && let Some(reason) = &row.loss_reason
            && let Some(index) = LOSS_REASONS.iter().position(|value| value == reason)
        {
            self.by_reason[index] += row.count;
        }
        match row.assignee_membership_id {
            Some(id) if !members.iter().any(|member| member.id == id) => {
                add(self.removed.get_or_insert_with(Counts::default), counts);
            }
            assignee => entry(&mut self.by_lawyer, assignee, counts),
        }
        entry(&mut self.by_channel, row.source_channel.clone(), counts);
    }

    fn into_summary(self, members: &[MemberRow]) -> Summary {
        let total = self.total;
        Summary {
            totals: Totals {
                created: total.created,
                won: total.won,
                lost: total.lost,
                open: total.open,
                conversion_bp: conversion_bp(total.won, total.lost),
            },
            by_month: month_rows(&self.months, self.by_month),
            by_area: area_rows(self.by_area),
            by_loss_reason: loss_reason_rows(self.by_reason),
            by_lawyer: lawyer_rows(&self.by_lawyer, self.removed, members),
            by_channel: channel_rows(self.by_channel),
        }
    }
}

fn month_rows(months: &[Date], by_month: Vec<Counts>) -> Vec<MonthRow> {
    months
        .iter()
        .zip(by_month)
        .map(|(month, counts)| MonthRow {
            month: month_label(*month),
            created: counts.created,
            won: counts.won,
            lost: counts.lost,
        })
        .collect()
}

fn area_rows(by_area: Vec<Counts>) -> Vec<AreaRow> {
    PRACTICE_AREAS
        .iter()
        .zip(by_area)
        .filter(|(_, counts)| counts.created > 0)
        .map(|(area, counts)| AreaRow {
            area: (*area).to_owned(),
            created: counts.created,
            won: counts.won,
            lost: counts.lost,
            conversion_bp: conversion_bp(counts.won, counts.lost),
        })
        .collect()
}

fn loss_reason_rows(by_reason: Vec<i64>) -> Vec<LossReasonRow> {
    LOSS_REASONS
        .iter()
        .zip(by_reason)
        .filter(|(_, count)| *count > 0)
        .map(|(reason, count)| LossReasonRow {
            loss_reason: (*reason).to_owned(),
            count,
        })
        .collect()
}

fn lawyer_rows(by_lawyer: &[(Option<i64>, Counts)], removed: Option<Counts>, members: &[MemberRow]) -> Vec<LawyerRow> {
    let mut lawyers: Vec<LawyerRow> = by_lawyer
        .iter()
        .map(|(id, counts)| {
            let (kind, name) = match id {
                None => ("unassigned", None),
                Some(id) => match members.iter().find(|member| member.id == *id) {
                    Some(member) => ("member", Some(member.name.clone())),
                    None => ("removed", None),
                },
            };
            LawyerRow {
                kind,
                name,
                won: counts.won,
                lost: counts.lost,
                conversion_bp: conversion_bp(counts.won, counts.lost),
            }
        })
        .collect();
    if let Some(removed) = removed {
        lawyers.push(LawyerRow {
            kind: "removed",
            name: None,
            won: removed.won,
            lost: removed.lost,
            conversion_bp: conversion_bp(removed.won, removed.lost),
        });
    }
    // Named members first (by name), then removed members, then unassigned, so the table order is stable.
    lawyers.sort_by(|a, b| {
        let rank = |row: &LawyerRow| match row.kind {
            "member" => 0,
            "removed" => 1,
            _ => 2,
        };
        rank(a).cmp(&rank(b)).then_with(|| a.name.cmp(&b.name))
    });
    lawyers
}

fn channel_rows(by_channel: Vec<(Option<String>, Counts)>) -> Vec<ChannelRow> {
    let mut channels: Vec<ChannelRow> = by_channel
        .into_iter()
        .map(|(channel, counts)| ChannelRow {
            channel,
            created: counts.created,
            won: counts.won,
            lost: counts.lost,
            conversion_bp: conversion_bp(counts.won, counts.lost),
        })
        .collect();
    channels.sort_by_key(|row| {
        row.channel
            .as_deref()
            .and_then(|value| CHANNELS.iter().position(|known| *known == value))
            .unwrap_or(CHANNELS.len())
    });
    channels
}

fn add(target: &mut Counts, other: Counts) {
    target.created += other.created;
    target.won += other.won;
    target.lost += other.lost;
    target.open += other.open;
}

fn entry<K: PartialEq>(rows: &mut Vec<(K, Counts)>, key: K, counts: Counts) {
    match rows.iter_mut().find(|(existing, _)| *existing == key) {
        Some((_, total)) => add(total, counts),
        None => rows.push((key, counts)),
    }
}

/// `YYYY-MM` to the first day of that month, or `None` for anything else.
fn parse_month(value: &str) -> Option<Date> {
    let bytes = value.as_bytes();
    if bytes.len() != 7 || bytes[4] != b'-' {
        return None;
    }
    // `str::parse` accepts a leading `+`, so check every byte is an ASCII digit first.
    let digits = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
    if !digits(&value[..4]) || !digits(&value[5..]) {
        return None;
    }
    let year: i16 = value[..4].parse().ok()?;
    let month: i8 = value[5..].parse().ok()?;
    if !(1..=12).contains(&month) {
        return None;
    }
    Some(civil::date(year, month, 1))
}

fn month_index(date: Date) -> i32 {
    i32::from(date.year()) * 12 + i32::from(date.month()) - 1
}

fn add_months(date: Date, months: i32) -> Date {
    let index = month_index(date) + months;
    let year = i16::try_from(index.div_euclid(12)).unwrap_or(i16::MAX);
    let month = i8::try_from(index.rem_euclid(12) + 1).unwrap_or(1);
    civil::date(year, month, 1)
}

fn month_range(from: Date, to: Date) -> Vec<Date> {
    (month_index(from)..=month_index(to))
        .map(|index| add_months(from, index - month_index(from)))
        .collect()
}

fn month_label(date: Date) -> String {
    format!("{:04}-{:02}", date.year(), date.month())
}
