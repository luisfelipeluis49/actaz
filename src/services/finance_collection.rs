//! Cash flow, delinquency, contract charges and collection reminders (#48).
use std::collections::BTreeMap;
use std::str::FromStr;

use laravel::crypt::Encrypted;
use laravel::db::{self, FromRow};
use laravel::time::civil::{Date, Weekday};
use laravel::time::{Dates, ToSpan};
use num_bigint::{BigInt, Sign};
use num_integer::Integer;
use serde::Serialize;
use serde_json::json;

use crate::services::finance::FinanceTitle;
use crate::services::finance::parse_brl_cents;
use crate::support::deadlines::{CourtRef, NationalCalendar, NonWorkingDays, NonWorkingKind};

pub const DEFAULT_REMINDER_OFFSETS: [i16; 5] = [-2, 3, 7, 15, 30];

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CashFlowRow {
    pub period: String,
    pub bucket: String,
    pub realized_in_cents: String,
    pub realized_out_cents: String,
    pub projected_in_cents: String,
    pub projected_out_cents: String,
    pub personal_expense_cents: String,
    pub running_balance_cents: String,
}

#[derive(Default)]
struct FlowTotals {
    realized_in: i128,
    realized_out: i128,
    projected_in: i128,
    projected_out: i128,
    personal_expense: i128,
}

#[derive(FromRow)]
struct FlowEntry {
    amount_cents: i64,
    direction: String,
    occurred_on: String,
    nature: String,
}

#[derive(FromRow)]
struct FlowTitle {
    id: i64,
    amount_cents: i64,
    paid_cents: i64,
    kind: String,
    due_on: String,
    status: String,
    nature: String,
    category_code: String,
}

#[derive(FromRow, Serialize)]
pub struct AgingRow {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contact_id: Option<i64>,
    pub client_name: Option<String>,
    pub due_on: String,
    pub overdue_days: i64,
    pub bucket: String,
    pub outstanding_cents: String,
    pub description: String,
    pub case_reference: Option<String>,
    #[serde(skip_serializing)]
    pub legal_case_id: Option<i64>,
}

#[derive(FromRow)]
struct StoredAgingRow {
    title_id: i64,
    contact_id: Option<i64>,
    client_name: Option<String>,
    due_on: String,
    overdue_days: i64,
    bucket: String,
    outstanding_cents: String,
    description: Encrypted<String>,
    legal_case_id: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChargeBreakdown {
    pub principal_cents: i64,
    pub correction_cents: i64,
    pub interest_cents: i64,
    pub multa_cents: i64,
    pub total_cents: i64,
}

#[derive(Debug, Serialize)]
pub struct ChargePreview {
    pub title_id: i64,
    pub principal_cents: String,
    pub correction_cents: String,
    pub interest_cents: String,
    pub multa_cents: String,
    pub extra_cents: String,
    pub error: Option<String>,
}

#[derive(FromRow, Serialize)]
pub struct ChargeConfig {
    pub title_id: i64,
    pub multa_bps: i32,
    pub encargos_mode: String,
    pub contratual_monthly_bps: Option<i32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MultaBand {
    Allowed,
    Warning,
    Blocked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EncargosMode {
    Legal,
    Contractual,
    None,
}

#[derive(Clone, Debug)]
struct ExactRatio {
    numerator: BigInt,
    denominator: BigInt,
}

impl ExactRatio {
    fn new(mut numerator: BigInt, mut denominator: BigInt) -> Self {
        if denominator.sign() == Sign::Minus {
            numerator = -numerator;
            denominator = -denominator;
        }
        let divisor = numerator.gcd(&denominator);
        Self {
            numerator: numerator / &divisor,
            denominator: denominator / divisor,
        }
    }

    fn integer(value: i64) -> Self {
        Self::new(BigInt::from(value), BigInt::from(1_i8))
    }

    fn add(&self, other: &Self) -> Self {
        Self::new(
            &self.numerator * &other.denominator + &other.numerator * &self.denominator,
            &self.denominator * &other.denominator,
        )
    }

    fn subtract(&self, other: &Self) -> Self {
        Self::new(
            &self.numerator * &other.denominator - &other.numerator * &self.denominator,
            &self.denominator * &other.denominator,
        )
    }

    fn multiply(&self, other: &Self) -> Self {
        Self::new(
            &self.numerator * &other.numerator,
            &self.denominator * &other.denominator,
        )
    }

    fn round_half_up_to_i64(&self) -> Result<i64, String> {
        let mut rounded = &self.numerator / &self.denominator;
        let remainder = &self.numerator % &self.denominator;
        if remainder.magnitude() * 2_u8 >= *self.denominator.magnitude() {
            match self.numerator.sign() {
                Sign::Minus => rounded -= 1,
                Sign::Plus => rounded += 1,
                Sign::NoSign => {}
            }
        }
        rounded
            .to_string()
            .parse::<i64>()
            .map_err(|_| "Cálculo dos encargos excedeu o limite.".to_owned())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, FromRow)]
pub struct IndexRate {
    pub series: String,
    pub month: Date,
    pub rate_ppm: i64,
}

#[derive(FromRow, Serialize)]
pub struct EconomicIndexRow {
    pub id: i64,
    pub series: String,
    pub month: String,
    pub rate_ppm: String,
}

#[derive(FromRow, Serialize)]
pub struct ReminderRow {
    pub id: i64,
    pub title_id: i64,
    pub offset_days: i16,
    pub channel: String,
    pub timezone: String,
    pub scheduled_at: String,
    pub status: String,
}

#[derive(FromRow)]
struct ReminderDue {
    id: i64,
    firm_id: i64,
}

#[derive(FromRow)]
struct TaskTarget {
    case_id: Option<i64>,
    assignee_id: Option<i64>,
    title_id: i64,
    firm_id: i64,
    due_on: String,
}

#[derive(FromRow)]
struct StoredChargeConfig {
    title_id: i64,
    multa_bps: i32,
    encargos_mode: String,
    contratual_monthly_bps: Option<i32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SweepReport {
    pub queued: u32,
    pub cancelled: u32,
    pub tasks_created: u32,
}

pub fn multa_band(multa_bps: i32) -> MultaBand {
    match multa_bps {
        0..=1000 => MultaBand::Allowed,
        1001..=10000 => MultaBand::Warning,
        _ => MultaBand::Blocked,
    }
}

/// Computes late charges exactly from decimal index rates; rounds each cent component once.
pub fn compute_charges(
    principal_cents: i64,
    due_on: Date,
    paid_on: Date,
    multa_bps: i32,
    mode: EncargosMode,
    contractual_monthly_bps: Option<i32>,
    indices: &[IndexRate],
) -> Result<ChargeBreakdown, String> {
    if principal_cents < 0 || !(0..=10000).contains(&multa_bps) {
        return Err("Parâmetros de encargos inválidos.".into());
    }
    if paid_on <= due_on {
        return Ok(ChargeBreakdown {
            principal_cents,
            correction_cents: 0,
            interest_cents: 0,
            multa_cents: 0,
            total_cents: principal_cents,
        });
    }

    let mut factor = ExactRatio::integer(1);
    let mut legal_interest = ExactRatio::integer(0);
    let mut contractual_interest = ExactRatio::integer(0);
    let mut day = due_on;
    while day < paid_on {
        let month = Date::new(day.year(), day.month(), 1).expect("valid month");
        let next_month = month.checked_add(1.month()).map_err(|_| "Data inválida".to_owned())?;
        let period_end = std::cmp::min(next_month, paid_on);
        let days = i64::from((period_end - day).get_days());
        let days_in_month = i64::from(month.days_in_month());
        if mode == EncargosMode::Legal {
            let ppm = indices
                .iter()
                .find(|rate| rate.month == month && rate.series == "ipca")
                .ok_or_else(|| format!("índice de {:02}/{:04} não cadastrado", month.month(), month.year()))?
                .rate_ppm;
            if ppm <= -1_000_000 {
                return Err("Taxa IPCA inválida.".into());
            }
            let prorated_rate = ExactRatio::new(
                BigInt::from(ppm) * BigInt::from(days),
                BigInt::from(1_000_000_i64) * BigInt::from(days_in_month),
            );
            factor = factor.multiply(&ExactRatio::integer(1).add(&prorated_rate));
        }
        match mode {
            EncargosMode::Legal => {
                let rate = indices
                    .iter()
                    .find(|rate| rate.month == month && rate.series == "taxa_legal")
                    .ok_or_else(|| format!("índice de {:02}/{:04} não cadastrado", month.month(), month.year()))?
                    .rate_ppm
                    .max(0);
                let period_interest = ExactRatio::new(
                    BigInt::from(rate) * BigInt::from(days),
                    BigInt::from(1_000_000_i64) * BigInt::from(days_in_month),
                );
                legal_interest = legal_interest.add(&period_interest);
            }
            EncargosMode::Contractual => {
                let bps = contractual_monthly_bps.ok_or_else(|| "Informe a taxa mensal contratual.".to_owned())?;
                let period_interest = ExactRatio::new(
                    BigInt::from(bps) * BigInt::from(days),
                    BigInt::from(10_000_i64) * BigInt::from(days_in_month),
                );
                contractual_interest = contractual_interest.add(&period_interest);
            }
            EncargosMode::None => {}
        }
        day = period_end;
    }
    let principal = ExactRatio::integer(principal_cents);
    let corrected = principal.multiply(&factor);
    let correction = corrected.subtract(&principal).round_half_up_to_i64()?;
    let interest_rate = if mode == EncargosMode::Legal {
        legal_interest
    } else {
        contractual_interest
    };
    let interest = corrected.multiply(&interest_rate).round_half_up_to_i64()?;
    let multa = principal
        .multiply(&ExactRatio::new(BigInt::from(multa_bps), BigInt::from(10_000_i64)))
        .round_half_up_to_i64()?;
    let correction = i128::from(correction);
    let interest = i128::from(interest);
    let multa = i128::from(multa);
    let total = i128::from(principal_cents) + correction + interest + multa;
    Ok(ChargeBreakdown {
        principal_cents,
        correction_cents: i64::try_from(correction).map_err(|_| "Cálculo dos encargos excedeu o limite.".to_owned())?,
        interest_cents: i64::try_from(interest).map_err(|_| "Cálculo dos encargos excedeu o limite.".to_owned())?,
        multa_cents: i64::try_from(multa).map_err(|_| "Cálculo dos encargos excedeu o limite.".to_owned())?,
        total_cents: i64::try_from(total).map_err(|_| "Cálculo dos encargos excedeu o limite.".to_owned())?,
    })
}

pub fn national_business_day(date: Date) -> bool {
    !matches!(date.weekday(), Weekday::Saturday | Weekday::Sunday)
        && !NationalCalendar
            .non_working_reason(&CourtRef::unknown(), date)
            .is_some_and(|reason| reason.kind == NonWorkingKind::Holiday)
}

pub fn next_reminder_date(mut date: Date) -> Date {
    for _ in 0..14 {
        if national_business_day(date) {
            return date;
        }
        date = date.checked_add(1.day()).expect("reminder dates stay within calendar");
    }
    date
}

pub fn next_send_slot(date: Date, hour: u8, minute: u8) -> (Date, u8, u8) {
    if national_business_day(date) {
        if hour < 8 {
            return (date, 9, 0);
        }
        if hour < 18 || (hour == 18 && minute == 0) {
            return (date, hour, minute);
        }
    }
    let next = if national_business_day(date) && (hour > 18 || (hour == 18 && minute > 0)) {
        date.checked_add(1.day()).expect("reminder dates stay within calendar")
    } else {
        date
    };
    (next_reminder_date(next), 9, 0)
}

/// Fixed pt-BR collection content always references the finance title id.
pub fn reminder_content(title_id: i64, due_on: Date, amount_cents: i64) -> (String, String) {
    let subject = format!(
        "Honorários advocatícios — Fatura/Título nº {title_id} — Ref. {:02}/{:04}",
        due_on.month(),
        due_on.year()
    );
    let body = format!(
        "Honorários advocatícios\nTítulo nº {title_id}\nValor: R$ {}, vencimento em {:02}/{:02}/{:04}.\n{{nome e contato do escritório}}",
        format_cents(amount_cents),
        due_on.day(),
        due_on.month(),
        due_on.year()
    );
    (subject, body)
}

fn format_cents(cents: i64) -> String {
    format!("{},{:02}", cents / 100, cents.unsigned_abs() % 100)
}

pub async fn cash_flow(
    firm_id: i64,
    from: &str,
    until: &str,
    grouping: &str,
    account_id: Option<i64>,
) -> laravel::Result<Vec<CashFlowRow>> {
    let personal_allowed = db::query!("SELECT legal_form='autonomo_pf' FROM firms WHERE id={firm_id}")
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    let entries = db::query!(
        "SELECT e.amount_cents, e.direction, e.occurred_on::text AS occurred_on,c.nature
        FROM finance_entries e JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id
        WHERE e.firm_id={firm_id} AND e.occurred_on BETWEEN {from}::date AND {until}::date
          AND ({account_id}::bigint IS NULL OR e.account_id={account_id})
          AND c.nature NOT IN ('transferencia','passivo_terceiros')
          AND (c.nature <> 'despesa_pessoal' OR {personal_allowed})"
    )
    .select_as::<FlowEntry>()
    .await?;
    let titles = db::query!("SELECT t.id,t.amount_cents,COALESCE(sum(s.principal_cents) FILTER (WHERE s.reversed_by_entry_id IS NULL),0)::bigint AS paid_cents,
        t.kind,t.due_on::text AS due_on,t.status,c.nature,c.code AS category_code
        FROM finance_titles t JOIN finance_categories c ON c.firm_id=t.firm_id AND c.id=t.category_id
        LEFT JOIN finance_title_settlements s ON s.firm_id=t.firm_id AND s.title_id=t.id
        WHERE t.firm_id={firm_id} AND t.due_on BETWEEN {from}::date AND {until}::date
          AND ({account_id}::bigint IS NULL OR t.default_account_id={account_id})
          AND c.nature NOT IN ('transferencia','passivo_terceiros')
        GROUP BY t.id,c.nature,c.code ORDER BY t.due_on,t.id")
        .select_as::<FlowTitle>().await?;
    let current = db::query!(
        "SELECT COALESCE(sum(CASE WHEN a.kind='transitoria_terceiros' THEN 0
                ELSE b.balance_cents-COALESCE(held.balance_cents,0) END),0)::text
        FROM finance_account_balances b
        JOIN finance_accounts a ON a.firm_id=b.firm_id AND a.id=b.account_id
        LEFT JOIN LATERAL (
            SELECT sum(CASE WHEN e.direction='entrada' THEN e.amount_cents ELSE -e.amount_cents END)::bigint AS balance_cents
            FROM finance_entries e JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id
            WHERE e.firm_id=b.firm_id AND e.account_id=b.account_id AND c.nature='passivo_terceiros'
        ) held ON TRUE
        WHERE b.firm_id={firm_id} AND ({account_id}::bigint IS NULL OR b.account_id={account_id})"
    )
    .scalar::<String>()
    .await?
    .unwrap_or_else(|| "0".into())
    .parse::<i128>()
    .unwrap_or(0);
    let mut grouped: BTreeMap<(String, String), FlowTotals> = BTreeMap::new();
    for entry in entries {
        let date = Date::from_str(&entry.occurred_on).map_err(|_| laravel::abort(500))?;
        let key = period_key(date, grouping);
        let personal = personal_allowed && entry.nature == "despesa_pessoal";
        let slot = grouped
            .entry((key, if personal { "Pessoal" } else { "Realizado" }.into()))
            .or_default();
        if personal {
            let amount = i128::from(entry.amount_cents);
            slot.personal_expense += if entry.direction == "entrada" { -amount } else { amount };
        } else if entry.direction == "entrada" {
            slot.realized_in += i128::from(entry.amount_cents);
        } else {
            slot.realized_out += i128::from(entry.amount_cents);
        }
    }
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date();
    for title in titles {
        if !matches!(title.status.as_str(), "aberto" | "parcial") {
            continue;
        }
        let due = Date::from_str(&title.due_on).map_err(|_| laravel::abort(500))?;
        let outstanding = title.amount_cents.saturating_sub(title.paid_cents);
        if outstanding <= 0 {
            continue;
        }
        let bucket = if due < today { "Vencidos" } else { "Projetado" };
        let key = if due < today {
            "Vencidos".to_owned()
        } else {
            period_key(due, grouping)
        };
        let slot = grouped.entry((key, bucket.into())).or_default();
        if title.kind == "receber" {
            slot.projected_in += i128::from(outstanding);
        } else if personal_allowed && title.nature == "despesa_pessoal" {
            slot.personal_expense += i128::from(outstanding);
        } else {
            slot.projected_out += i128::from(outstanding);
        }
        let _ = (title.id, title.category_code);
    }
    let mut balance = current;
    let mut rows = grouped.into_iter().collect::<Vec<_>>();
    rows.sort_by_key(|((period, bucket), _)| {
        if bucket == "Vencidos" {
            (0, String::new())
        } else {
            (1, period.clone())
        }
    });
    Ok(rows
        .into_iter()
        .map(|((period, bucket), row)| {
            balance += row.projected_in - row.projected_out;
            CashFlowRow {
                period,
                bucket,
                realized_in_cents: row.realized_in.to_string(),
                realized_out_cents: row.realized_out.to_string(),
                projected_in_cents: row.projected_in.to_string(),
                projected_out_cents: row.projected_out.to_string(),
                personal_expense_cents: row.personal_expense.to_string(),
                running_balance_cents: balance.to_string(),
            }
        })
        .collect())
}

fn period_key(date: Date, grouping: &str) -> String {
    match grouping {
        "month" => format!("{:04}-{:02}", date.year(), date.month()),
        "week" => {
            let offset = match date.weekday() {
                Weekday::Monday => 0,
                Weekday::Tuesday => 1,
                Weekday::Wednesday => 2,
                Weekday::Thursday => 3,
                Weekday::Friday => 4,
                Weekday::Saturday => 5,
                Weekday::Sunday => 6,
            };
            date.checked_sub(offset.days())
                .unwrap_or(date)
                .format("%Y-%m-%d")
                .to_string()
        }
        _ => date.to_string(),
    }
}

pub async fn aging(firm_id: i64, today: Date) -> laravel::Result<Vec<AgingRow>> {
    let rows = db::query!("SELECT t.id AS title_id,l.contact_id,c.name AS client_name,t.due_on::text AS due_on,
        ({today}::date-t.due_on)::bigint AS overdue_days,
        CASE WHEN ({today}::date-t.due_on) <= 30 THEN '1–30' WHEN ({today}::date-t.due_on) <= 60 THEN '31–60'
             WHEN ({today}::date-t.due_on) <= 90 THEN '61–90' ELSE '>90' END AS bucket,
        (t.amount_cents-COALESCE(sum(s.principal_cents) FILTER (WHERE s.reversed_by_entry_id IS NULL),0))::text AS outstanding_cents,
        t.description,l.legal_case_id
        FROM finance_titles t LEFT JOIN finance_title_links l ON l.firm_id=t.firm_id AND l.title_id=t.id
        LEFT JOIN contacts c ON c.firm_id=l.firm_id AND c.id=l.contact_id
        LEFT JOIN finance_title_settlements s ON s.firm_id=t.firm_id AND s.title_id=t.id
        WHERE t.firm_id={firm_id} AND t.kind='receber' AND t.status IN ('aberto','parcial') AND t.due_on<{today}::date
        GROUP BY t.id,l.contact_id,c.name,l.legal_case_id ORDER BY c.name,t.due_on,t.id")
        .select_as::<StoredAgingRow>().await?;
    Ok(rows
        .into_iter()
        .map(|row| AgingRow {
            title_id: Some(row.title_id),
            contact_id: row.contact_id,
            client_name: row.client_name.or_else(|| Some("Sem cliente vinculado".into())),
            due_on: row.due_on,
            overdue_days: row.overdue_days,
            bucket: row.bucket,
            outstanding_cents: row.outstanding_cents,
            description: row.description.as_str().to_owned(),
            case_reference: None,
            legal_case_id: row.legal_case_id,
        })
        .collect())
}

pub async fn indices(firm_id: i64) -> laravel::Result<Vec<EconomicIndexRow>> {
    db::query!("SELECT id,series,month::text AS month,rate_ppm::text AS rate_ppm FROM economic_indices WHERE firm_id={firm_id} ORDER BY month DESC,series,id DESC")
        .select_as::<EconomicIndexRow>().await
}

pub async fn save_index(
    firm_id: i64,
    index_id: Option<i64>,
    series: &str,
    month: &str,
    rate_ppm: i64,
    user_id: i64,
) -> laravel::Result<i64> {
    let month_date = Date::from_str(month).map_err(|_| laravel::abort(404))?;
    if !matches!(series, "ipca" | "taxa_legal") || month_date.day() != 1 {
        return Err(laravel::validation::InvalidInput::new().into());
    }
    db::transaction(async |tx| {
        tx.query("SELECT id FROM firms WHERE id=$1 FOR SHARE")
            .bind(firm_id)
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
        let id = if let Some(index_id) = index_id {
            tx.query("UPDATE economic_indices SET series=$1,month=$2,rate_ppm=$3,updated_at=now() WHERE firm_id=$4 AND id=$5 RETURNING id")
                .bind(series).bind(month_date).bind(rate_ppm).bind(firm_id).bind(index_id).scalar::<i64>().await?.ok_or_else(||laravel::abort(404))?
        } else {
            tx.query("INSERT INTO economic_indices(firm_id,series,month,rate_ppm) VALUES($1,$2,$3,$4)
                ON CONFLICT(firm_id,series,month) DO UPDATE SET rate_ppm=EXCLUDED.rate_ppm,updated_at=now() RETURNING id")
                .bind(firm_id).bind(series).bind(month_date).bind(rate_ppm).scalar::<i64>().await?.ok_or_else(||laravel::abort(500))?
        };
        tx.query("INSERT INTO activity_log(firm_id,user_id,action,subject_type,subject_id,metadata,created_at) VALUES($1,$2,'finance.economic_index.saved','EconomicIndex',$3,$4,now())")
            .bind(firm_id).bind(user_id).bind(id).bind(json!({"kind":series})).insert().await?;
        Ok(id)
    }).await
}

pub async fn title_indices(firm_id: i64, due_on: Date, through: Date) -> laravel::Result<Vec<IndexRate>> {
    let first = Date::new(due_on.year(), due_on.month(), 1).map_err(|_| laravel::abort(500))?;
    let last = Date::new(through.year(), through.month(), 1).map_err(|_| laravel::abort(500))?;
    db::query!("SELECT series,month,rate_ppm FROM economic_indices WHERE firm_id={firm_id} AND month BETWEEN {first} AND {last}")
        .select_as::<IndexRate>().await
}

pub async fn save_charges(
    firm_id: i64,
    title_id: i64,
    multa_bps: i32,
    mode: &str,
    monthly_bps: Option<i32>,
    confirm_warning: bool,
    user_id: i64,
) -> laravel::Result<()> {
    match multa_band(multa_bps) {
        MultaBand::Blocked => return Err(laravel::validation::InvalidInput::new().into()),
        MultaBand::Warning if !confirm_warning => return Err(laravel::validation::InvalidInput::new().into()),
        _ => {}
    }
    if !matches!(mode, "legal" | "contratual" | "nenhum")
        || (mode == "contratual") != monthly_bps.is_some()
        || monthly_bps.is_some_and(|rate| !(0..=10_000).contains(&rate))
    {
        return Err(laravel::validation::InvalidInput::new().into());
    }
    db::transaction(async |tx| {
        tx.query("SELECT id FROM firms WHERE id=$1 FOR SHARE")
            .bind(firm_id)
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
        tx.query("SELECT id FROM finance_titles WHERE firm_id=$1 AND id=$2 AND kind='receber' FOR UPDATE")
            .bind(firm_id)
            .bind(title_id)
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
        tx.query("INSERT INTO finance_title_charges(firm_id,title_id,multa_bps,encargos_mode,contratual_monthly_bps) VALUES($1,$2,$3,$4,$5)
            ON CONFLICT(firm_id,title_id) DO UPDATE SET multa_bps=EXCLUDED.multa_bps,encargos_mode=EXCLUDED.encargos_mode,contratual_monthly_bps=EXCLUDED.contratual_monthly_bps,updated_at=now()")
            .bind(firm_id).bind(title_id).bind(multa_bps).bind(mode).bind(monthly_bps).insert().await?;
        tx.query("INSERT INTO activity_log(firm_id,user_id,action,subject_type,subject_id,metadata,created_at) VALUES($1,$2,'finance.title.charges_saved','FinanceTitle',$3,$4,now())")
            .bind(firm_id).bind(user_id).bind(title_id).bind(json!({"kind":"receber"})).insert().await?;
        Ok(())
    }).await
}

pub async fn title_reminders(firm_id: i64, title_id: i64) -> laravel::Result<Vec<ReminderRow>> {
    db::query!("SELECT id,title_id,offset_days,channel,timezone,scheduled_at::text AS scheduled_at,status FROM collection_reminders WHERE firm_id={firm_id} AND title_id={title_id} AND active=true ORDER BY offset_days,channel")
        .select_as::<ReminderRow>().await
}

pub async fn reminders_for_titles(firm_id: i64) -> laravel::Result<Vec<ReminderRow>> {
    db::query!("SELECT id,title_id,offset_days,channel,timezone,scheduled_at::text AS scheduled_at,status FROM collection_reminders WHERE firm_id={firm_id} AND active=true ORDER BY title_id,offset_days,channel")
        .select_as::<ReminderRow>().await
}

pub async fn charge_settings(firm_id: i64) -> laravel::Result<Vec<ChargeConfig>> {
    db::query!("SELECT title_id,multa_bps,encargos_mode,contratual_monthly_bps FROM finance_title_charges WHERE firm_id={firm_id}")
        .select_as::<ChargeConfig>().await
}

pub async fn charge_previews(
    firm_id: i64,
    titles: &[FinanceTitle],
    paid_on: Date,
) -> laravel::Result<Vec<ChargePreview>> {
    let configs = db::query!("SELECT title_id,multa_bps,encargos_mode,contratual_monthly_bps FROM finance_title_charges WHERE firm_id={firm_id}")
        .select_as::<StoredChargeConfig>().await?;
    let first_due = titles
        .iter()
        .filter_map(|title| Date::from_str(&title.due_on).ok())
        .min();
    let indices = if let Some(first_due) = first_due {
        let first = Date::new(first_due.year(), first_due.month(), 1).map_err(|_| laravel::abort(500))?;
        let last = Date::new(paid_on.year(), paid_on.month(), 1).map_err(|_| laravel::abort(500))?;
        db::query!("SELECT series,month,rate_ppm FROM economic_indices WHERE firm_id={firm_id} AND month BETWEEN {first} AND {last}")
            .select_as::<IndexRate>().await?
    } else {
        Vec::new()
    };
    Ok(titles
        .iter()
        .map(|title| {
            let principal = title.outstanding_cents.parse::<i64>().unwrap_or(0);
            let due = Date::from_str(&title.due_on).unwrap_or(paid_on);
            let settings = configs.iter().find(|config| config.title_id == title.id);
            let multa_bps = settings.map_or(0, |config| config.multa_bps);
            let mode = match settings.map_or("legal", |config| config.encargos_mode.as_str()) {
                "contratual" => EncargosMode::Contractual,
                "nenhum" => EncargosMode::None,
                _ => EncargosMode::Legal,
            };
            let monthly = settings.and_then(|config| config.contratual_monthly_bps);
            match compute_charges(principal, due, paid_on, multa_bps, mode, monthly, &indices) {
                Ok(breakdown) => ChargePreview {
                    title_id: title.id,
                    principal_cents: breakdown.principal_cents.to_string(),
                    correction_cents: breakdown.correction_cents.to_string(),
                    interest_cents: breakdown.interest_cents.to_string(),
                    multa_cents: breakdown.multa_cents.to_string(),
                    extra_cents: (breakdown.total_cents - breakdown.principal_cents).to_string(),
                    error: None,
                },
                Err(error) => ChargePreview {
                    title_id: title.id,
                    principal_cents: principal.to_string(),
                    correction_cents: "0".into(),
                    interest_cents: "0".into(),
                    multa_cents: "0".into(),
                    extra_cents: "0".into(),
                    error: Some(error),
                },
            }
        })
        .collect())
}

pub async fn charge_preview_for_title(
    firm_id: i64,
    title_id: i64,
    principal_cents: i64,
    paid_on: Date,
) -> laravel::Result<ChargePreview> {
    let title = db::query!("SELECT t.due_on::text,t.amount_cents-COALESCE(sum(s.principal_cents) FILTER (WHERE s.reversed_by_entry_id IS NULL),0)::bigint AS outstanding
        FROM finance_titles t LEFT JOIN finance_title_settlements s ON s.firm_id=t.firm_id AND s.title_id=t.id
        WHERE t.firm_id={firm_id} AND t.id={title_id} AND t.kind='receber' AND t.status IN ('aberto','parcial')
        GROUP BY t.id").select_one_as::<(String,i64)>().await?.ok_or_else(||laravel::abort(404))?;
    if principal_cents <= 0 || principal_cents > title.1 {
        return Err(laravel::validation::InvalidInput::new().into());
    }
    let due = Date::from_str(&title.0).map_err(|_| laravel::abort(500))?;
    let config = db::query!("SELECT multa_bps,encargos_mode,contratual_monthly_bps FROM finance_title_charges WHERE firm_id={firm_id} AND title_id={title_id}")
        .select_one_as::<(i32,String,Option<i32>)>().await?;
    let (multa, mode, monthly) = config.unwrap_or((0, "legal".into(), None));
    let mode = match mode.as_str() {
        "contratual" => EncargosMode::Contractual,
        "nenhum" => EncargosMode::None,
        _ => EncargosMode::Legal,
    };
    let indices = title_indices(firm_id, due, paid_on).await?;
    let result = compute_charges(principal_cents, due, paid_on, multa, mode, monthly, &indices);
    Ok(match result {
        Ok(breakdown) => ChargePreview {
            title_id,
            principal_cents: breakdown.principal_cents.to_string(),
            correction_cents: breakdown.correction_cents.to_string(),
            interest_cents: breakdown.interest_cents.to_string(),
            multa_cents: breakdown.multa_cents.to_string(),
            extra_cents: (breakdown.total_cents - breakdown.principal_cents).to_string(),
            error: None,
        },
        Err(error) => ChargePreview {
            title_id,
            principal_cents: principal_cents.to_string(),
            correction_cents: "0".into(),
            interest_cents: "0".into(),
            multa_cents: "0".into(),
            extra_cents: "0".into(),
            error: Some(error),
        },
    })
}

pub async fn save_reminders(
    firm_id: i64,
    title_id: i64,
    offsets: &[i16],
    channels: &[String],
    client_timezone: &str,
    user_id: i64,
) -> laravel::Result<()> {
    let title = db::query!(
        "SELECT t.due_on::text,l.contact_id,c.contact_type,c.email,c.phone FROM finance_titles t
        LEFT JOIN finance_title_links l ON l.firm_id=t.firm_id AND l.title_id=t.id
        LEFT JOIN contacts c ON c.firm_id=l.firm_id AND c.id=l.contact_id
        WHERE t.firm_id={firm_id} AND t.id={title_id} AND t.kind='receber'"
    )
    .select_one_as::<(String, Option<i64>, Option<String>, Option<String>, Option<String>)>()
    .await?;
    let Some((due_text, contact_id, contact_type, contact_email, contact_phone)) = title else {
        return Err(laravel::abort(404));
    };
    if offsets.len() > 5
        || offsets.iter().any(|d| !(-30..=30).contains(d))
        || offsets.iter().collect::<std::collections::BTreeSet<_>>().len() != offsets.len()
        || channels.iter().any(|c| !matches!(c.as_str(), "email" | "whatsapp"))
        || channels.iter().collect::<std::collections::BTreeSet<_>>().len() != channels.len()
    {
        return Err(laravel::validation::InvalidInput::new().into());
    }
    let due = Date::from_str(&due_text).map_err(|_| laravel::abort(500))?;
    let timezone_valid = db::query!("SELECT EXISTS(SELECT 1 FROM pg_timezone_names WHERE name={client_timezone})")
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    if !timezone_valid || (!channels.is_empty() && offsets.is_empty()) {
        return Err(laravel::validation::InvalidInput::new().into());
    }
    db::transaction(async |tx| {
        tx.query("SELECT id FROM firms WHERE id=$1 FOR SHARE")
            .bind(firm_id)
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
        let status = tx.query("SELECT status FROM finance_titles WHERE firm_id=$1 AND id=$2 AND kind='receber' FOR UPDATE")
            .bind(firm_id).bind(title_id).scalar::<String>().await?.ok_or_else(||laravel::abort(404))?;
        if !matches!(status.as_str(), "aberto" | "parcial") {
            return Err(laravel::validation::InvalidInput::new().into());
        }
        if let Some(contact_id) = contact_id {
            tx.query("UPDATE contacts SET timezone=$1 WHERE firm_id=$2 AND id=$3").bind(client_timezone).bind(firm_id).bind(contact_id).update().await?;
        }
        tx.query("UPDATE collection_outbox SET status='cancelado' WHERE firm_id=$1 AND title_id=$2 AND status='pendente'")
            .bind(firm_id).bind(title_id).update().await?;
        tx.query("UPDATE collection_reminders SET active=false WHERE firm_id=$1 AND title_id=$2 AND active=true")
            .bind(firm_id).bind(title_id).update().await?;
        tx.query("DELETE FROM collection_reminders r WHERE r.firm_id=$1 AND r.title_id=$2 AND NOT EXISTS
            (SELECT 1 FROM collection_outbox o WHERE o.firm_id=r.firm_id AND o.reminder_id=r.id)")
            .bind(firm_id).bind(title_id).delete().await?;
        for offset in offsets {
            let date = next_send_slot(due.checked_add(i64::from(*offset).days()).map_err(|_|laravel::abort(500))?, 9, 0).0;
            for channel in channels {
                let has_recipient = contact_type.as_deref() == Some("client") && match channel.as_str() {
                    "email" => contact_email.is_some(),
                    "whatsapp" => contact_phone.is_some(),
                    _ => false,
                };
                let status = if has_recipient { "agendada" } else { "sem_destinatario" };
                tx.query("INSERT INTO collection_reminders(firm_id,title_id,offset_days,channel,timezone,scheduled_at,status)
                    VALUES($1,$2,$3,$4,$5,(($6::date + time '09:00') AT TIME ZONE $5),$7)")
                    .bind(firm_id).bind(title_id).bind(*offset).bind(channel).bind(client_timezone).bind(date.to_string()).bind(status).insert().await?;
            }
        }
        tx.query("INSERT INTO activity_log(firm_id,user_id,action,subject_type,subject_id,metadata,created_at) VALUES($1,$2,'finance.collection_reminders.saved','FinanceTitle',$3,$4,now())")
            .bind(firm_id).bind(user_id).bind(title_id).bind(json!({"kind":"receber"})).insert().await?;
        Ok(())
    }).await
}

pub async fn sweep(now: laravel::time::Timestamp) -> laravel::Result<SweepReport> {
    let today = now.in_tz("America/Sao_Paulo")?.date();
    let cancelled = db::query!(
        "UPDATE collection_outbox o SET status='cancelado' FROM finance_titles t
        WHERE o.firm_id=t.firm_id AND o.title_id=t.id AND t.status IN ('quitado','cancelado') AND o.status='pendente'"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE collection_reminders r SET active=false FROM finance_titles t
        WHERE r.firm_id=t.firm_id AND r.title_id=t.id AND t.status IN ('quitado','cancelado') AND r.active=true"
    )
    .update()
    .await?;
    let due = db::query!(
        "SELECT r.id,r.firm_id FROM collection_reminders r
        JOIN finance_titles t ON t.firm_id=r.firm_id AND t.id=r.title_id
        WHERE r.active=true AND r.scheduled_at <= {now} AND t.status IN ('aberto','parcial') ORDER BY r.scheduled_at,r.id"
    )
    .select_as::<ReminderDue>()
    .await?;
    let mut report = SweepReport {
        cancelled: cancelled as u32,
        ..SweepReport::default()
    };
    for reminder in due {
        let inserted = db::transaction(async |tx| {
            tx.query("SELECT id FROM firms WHERE id=$1 FOR SHARE")
                .bind(reminder.firm_id)
                .select_as::<(i64,)>()
                .await?
                .first()
                .ok_or_else(|| laravel::abort(404))?;
            let Some((title_id, title_status, channel, contact_id, contact_type, email, phone)) = tx.query("SELECT t.id,t.status,r.channel,l.contact_id,c.contact_type,c.email,c.phone
                FROM collection_reminders r JOIN finance_titles t ON t.firm_id=r.firm_id AND t.id=r.title_id
                LEFT JOIN finance_title_links l ON l.firm_id=t.firm_id AND l.title_id=t.id
                LEFT JOIN contacts c ON c.firm_id=l.firm_id AND c.id=l.contact_id
                WHERE r.firm_id=$1 AND r.id=$2 AND r.active=true FOR UPDATE OF t,r")
                .bind(reminder.firm_id).bind(reminder.id).select_one_as::<(i64,String,String,Option<i64>,Option<String>,Option<String>,Option<String>)>().await? else {
                return Ok(false);
            };
            if !matches!(title_status.as_str(), "aberto" | "parcial") {
                return Ok(false);
            }
            let has_recipient = contact_type.as_deref() == Some("client") && match channel.as_str() {
                "email" => email.is_some(),
                "whatsapp" => phone.is_some(),
                _ => false,
            };
            let Some(contact_id) = contact_id.filter(|_| has_recipient) else {
                tx.query("UPDATE collection_reminders SET status='sem_destinatario' WHERE firm_id=$1 AND id=$2")
                    .bind(reminder.firm_id).bind(reminder.id).update().await?;
                return Ok(false);
            };
            let inserted = tx.query("INSERT INTO collection_outbox(firm_id,reminder_id,title_id,contact_id,channel,subject,body)
                SELECT r.firm_id,r.id,t.id,$4,r.channel,
                'Honorários advocatícios — Fatura/Título nº ' || t.id::text || ' — Ref. ' || to_char(t.due_on,'MM/YYYY'),
                'Honorários advocatícios. Título nº ' || t.id::text || '. Valor: R$ ' ||
                    ((balance.outstanding_cents / 100)::text || ',' || lpad((balance.outstanding_cents % 100)::text,2,'0')) ||
                    ', vencimento em ' || to_char(t.due_on,'DD/MM/YYYY') || '.\n' || f.name || ' — ' || COALESCE(f.phone,'')
                FROM collection_reminders r JOIN finance_titles t ON t.firm_id=r.firm_id AND t.id=r.title_id
                JOIN firms f ON f.id=t.firm_id
                LEFT JOIN LATERAL (SELECT t.amount_cents-COALESCE(sum(s.principal_cents) FILTER (WHERE s.reversed_by_entry_id IS NULL),0)::bigint AS outstanding_cents
                    FROM finance_title_settlements s WHERE s.firm_id=t.firm_id AND s.title_id=t.id) balance ON true
                WHERE r.firm_id=$1 AND r.id=$2 AND t.id=$3 AND r.active=true AND t.status IN ('aberto','parcial')
                ON CONFLICT(firm_id,reminder_id) DO NOTHING RETURNING id")
                .bind(reminder.firm_id).bind(reminder.id).bind(title_id).bind(contact_id).scalar::<i64>().await?.is_some();
            if inserted {
                tx.query("UPDATE collection_reminders SET status='enfileirada' WHERE firm_id=$1 AND id=$2")
                    .bind(reminder.firm_id).bind(reminder.id).update().await?;
            }
            Ok(inserted)
        }).await?;
        report.queued += u32::from(inserted);
    }
    let targets = db::query!("SELECT t.id AS title_id,t.firm_id,l.legal_case_id AS case_id,t.due_on::text AS due_on,
        COALESCE(lc.responsible_user_id,admin_member.user_id) AS assignee_id
        FROM finance_titles t LEFT JOIN finance_title_links l ON l.firm_id=t.firm_id AND l.title_id=t.id
        LEFT JOIN legal_cases lc ON lc.firm_id=l.firm_id AND lc.id=l.legal_case_id
        LEFT JOIN LATERAL (SELECT fu.user_id FROM firm_user fu JOIN profiles p ON p.id=fu.profile_id
            WHERE fu.firm_id=t.firm_id AND fu.active=true AND p.name='Administrator' ORDER BY fu.id LIMIT 1) admin_member ON true
        LEFT JOIN finance_title_charges ch ON ch.firm_id=t.firm_id AND ch.title_id=t.id
        WHERE t.kind='receber' AND t.status='aberto' AND t.due_on + 30 <= {today}::date
          AND COALESCE(ch.collection_task_created_at IS NULL,true)")
        .select_as::<TaskTarget>().await?;
    for target in targets {
        let created = db::transaction(async |tx| {
            tx.query("SELECT id FROM firms WHERE id=$1 FOR SHARE")
                .bind(target.firm_id)
                .select_as::<(i64,)>()
                .await?
                .first()
                .ok_or_else(|| laravel::abort(404))?;
            let Some((status, ready)) = tx.query("SELECT status,t.due_on + 30 <= $2::date
                FROM finance_titles t WHERE t.firm_id=$1 AND t.id=$3 FOR UPDATE")
                .bind(target.firm_id).bind(today).bind(target.title_id).select_one_as::<(String,bool)>().await? else {
                return Ok(false);
            };
            if status != "aberto" || !ready {
                return Ok(false);
            }
            let made = tx.query("INSERT INTO tasks(firm_id,legal_case_id,assignee_id,area,title,description,status,due_on,priority,collection_title_id,created_at,updated_at)
                VALUES($1,$2,$3,'adm','Cobrança: título vencido há 30 dias',NULL,'todo',$5::date,'normal',$4,now(),now())
                ON CONFLICT(firm_id,collection_title_id) WHERE collection_title_id IS NOT NULL DO NOTHING RETURNING id")
                .bind(target.firm_id).bind(target.case_id).bind(target.assignee_id).bind(target.title_id)
                .bind(Date::from_str(&target.due_on).map_err(|_|laravel::abort(500))?.checked_add(30.days()).map_err(|_|laravel::abort(500))?)
                .scalar::<i64>().await?.is_some();
            tx.query("INSERT INTO finance_title_charges(firm_id,title_id) VALUES($1,$2) ON CONFLICT(firm_id,title_id) DO UPDATE SET collection_task_created_at=now(),updated_at=now()")
                .bind(target.firm_id).bind(target.title_id).insert().await?;
            Ok(made)
        }).await?;
        if created {
            report.tasks_created += 1;
        }
    }
    Ok(report)
}

pub fn billing_reference_cent(value: &str) -> Option<i64> {
    parse_brl_cents(value)
}
