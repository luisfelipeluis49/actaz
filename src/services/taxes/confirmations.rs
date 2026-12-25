use laravel::db::{self, FromRow, Transaction};
use laravel::time::civil::Date;
use serde::Serialize;
use serde_json::{Value, json};

use super::{SUBJECT_CONFIRMATION, cents_str};
use super::{TaxComputation, compute, current_month, estimate, profile};
use crate::models::record_activity;
use crate::services::finance;
use crate::support::pseudonym::readable_name;

#[derive(Clone, Debug, Serialize, FromRow)]
pub struct ConfirmationRow {
    pub id: i64,
    pub sequence: i32,
    pub period: String,
    pub regime: String,
    pub basis: String,
    pub profile_revision: i64,
    #[serde(with = "cents_str")]
    pub gross_revenue_cents: i64,
    #[serde(with = "cents_str")]
    pub estimated_cents: i64,
    #[serde(with = "cents_str")]
    pub credits_cents: i64,
    #[serde(with = "cents_str")]
    pub net_due_cents: i64,
    pub computed_sha256: String,
    pub confirmed_by: Option<String>,
    pub confirmed_at: String,
}

impl ConfirmationRow {
    fn with_readable_name(mut self) -> Self {
        self.confirmed_by = self.confirmed_by.as_deref().map(readable_name);
        self
    }
}

/// Snapshots of the month, newest first. Firm-scoped.
pub async fn confirmations(firm_id: i64, month: Date) -> laravel::Result<Vec<ConfirmationRow>> {
    let month = month.to_string();
    let rows = db::query!(
        "SELECT c.id, c.sequence, to_char(c.period_month, 'YYYY-MM') AS period, c.regime, c.basis,
            c.profile_revision, c.gross_revenue_cents, c.estimated_cents, c.credits_cents, c.net_due_cents,
            c.computed_sha256, COALESCE(u.name, c.confirmed_by_pseudonym) AS confirmed_by,
            to_char(c.created_at AT TIME ZONE 'America/Sao_Paulo', 'DD/MM/YYYY HH24:MI') AS confirmed_at
         FROM tax_period_confirmations c LEFT JOIN users u ON u.id = c.confirmed_by_user_id
         WHERE c.firm_id = {firm_id} AND c.period_month = {month}::date ORDER BY c.sequence DESC"
    )
    .select_as::<ConfirmationRow>()
    .await?;
    Ok(rows.into_iter().map(ConfirmationRow::with_readable_name).collect())
}

/// One snapshot with its stored computation, or `None` for a missing or foreign one.
pub async fn confirmation(firm_id: i64, id: i64) -> laravel::Result<Option<(ConfirmationRow, Value)>> {
    let Some(row) = db::query!(
        "SELECT c.id, c.sequence, to_char(c.period_month, 'YYYY-MM') AS period, c.regime, c.basis,
            c.profile_revision, c.gross_revenue_cents, c.estimated_cents, c.credits_cents, c.net_due_cents,
            c.computed_sha256, COALESCE(u.name, c.confirmed_by_pseudonym) AS confirmed_by,
            to_char(c.created_at AT TIME ZONE 'America/Sao_Paulo', 'DD/MM/YYYY HH24:MI') AS confirmed_at
         FROM tax_period_confirmations c LEFT JOIN users u ON u.id = c.confirmed_by_user_id
         WHERE c.firm_id = {firm_id} AND c.id = {id}"
    )
    .select_as::<ConfirmationRow>()
    .await?
    .into_iter()
    .next() else {
        return Ok(None);
    };
    let computed =
        db::query!("SELECT computed::text FROM tax_period_confirmations WHERE firm_id = {firm_id} AND id = {id}")
            .scalar::<String>()
            .await?
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .unwrap_or(Value::Null);
    Ok(Some((row.with_readable_name(), computed)))
}

/// Marks the month as "conferido": stores what the member saw. The profile row is locked and its revision checked
/// first, the month is recomputed in the same transaction, and a changed digest means the data moved under the member.
pub async fn confirm(
    firm_id: i64,
    user_id: i64,
    month: Date,
    expected_profile_revision: i64,
    expected_sha256: &str,
) -> laravel::Result<i64> {
    if month >= current_month()? {
        return Err(laravel::abort_with(
            422,
            "O mês ainda não terminou. Só é possível conferir meses já encerrados.",
        ));
    }
    profile(firm_id).await?;
    db::transaction(async |tx| {
        confirm_tx(tx, firm_id, user_id, month, expected_profile_revision, expected_sha256).await
    })
    .await
}

/// Recomputes the month, checks it still matches what the member saw, and stores the new snapshot.
async fn confirm_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    user_id: i64,
    month: Date,
    expected_profile_revision: i64,
    expected_sha256: &str,
) -> laravel::Result<i64> {
    // The firm first and then the profile, as closing a month does.
    if finance::is_closed_tx(tx, firm_id, &month.to_string()).await? {
        return Err(laravel::abort_with(
            409,
            "Este mês está fechado, e a estimativa do fechamento já está guardada.",
        ));
    }
    check_profile_revision_tx(tx, firm_id, expected_profile_revision).await?;
    let computation = compute(firm_id, month).await?;
    if computation.not_calculated.is_some() {
        return Err(laravel::abort_with(
            422,
            "O ActaZ não calcula este mês, então não há valores para conferir.",
        ));
    }
    if computation.digest() != expected_sha256 {
        return Err(laravel::abort_with(
            409,
            "Os valores mudaram desde que você abriu a página. Recarregue e confira novamente.",
        ));
    }
    let month_text = month.to_string();
    let sequence = next_sequence_tx(tx, firm_id, &month_text, &computation.digest()).await?;
    let id = insert_confirmation_tx(tx, firm_id, user_id, &month_text, sequence, &computation).await?;
    record_confirmed(firm_id, user_id, id, &computation.period, sequence).await?;
    Ok(id)
}

pub(super) async fn record_confirmed(
    firm_id: i64,
    user_id: i64,
    id: i64,
    period: &str,
    sequence: i32,
) -> laravel::Result<()> {
    record_activity(
        Some(firm_id),
        Some(user_id),
        "tax.period.confirmed",
        Some(SUBJECT_CONFIRMATION),
        Some(id),
        json!({"period": period, "sequence": sequence}),
    )
    .await?;
    Ok(())
}

/// Locks the profile row and fails when the member is looking at an older revision.
async fn check_profile_revision_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    expected_revision: i64,
) -> laravel::Result<()> {
    let revision = tx
        .query("SELECT revision FROM firm_tax_profiles WHERE firm_id = $1 FOR UPDATE")
        .bind(firm_id)
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if revision != expected_revision {
        return Err(laravel::abort_with(
            409,
            "O perfil tributário foi alterado em outra aba. Recarregue a página e tente novamente.",
        ));
    }
    Ok(())
}

/// The sequence number of the next snapshot of the month; refuses when the latest one has the same digest.
async fn next_sequence_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    month_text: &str,
    digest: &str,
) -> laravel::Result<i32> {
    let latest = latest_snapshot_tx(tx, firm_id, month_text).await?;
    if latest.as_ref().is_some_and(|row| row.sha256 == digest) {
        return Err(laravel::abort_with(
            409,
            "Este mês já foi conferido com estes mesmos valores.",
        ));
    }
    Ok(latest.map_or(1, |row| row.sequence + 1))
}

#[derive(FromRow)]
pub(super) struct LatestSnapshot {
    pub(super) id: i64,
    pub(super) sequence: i32,
    pub(super) sha256: String,
}

pub(super) async fn latest_snapshot_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    month_text: &str,
) -> laravel::Result<Option<LatestSnapshot>> {
    tx.query(
        "SELECT id, sequence, computed_sha256 AS sha256 FROM tax_period_confirmations
         WHERE firm_id = $1 AND period_month = $2::date ORDER BY sequence DESC LIMIT 1",
    )
    .bind(firm_id)
    .bind(month_text)
    .select_one_as::<LatestSnapshot>()
    .await
}

/// Stores the serialized computation as a new snapshot and returns its id.
pub(super) async fn insert_confirmation_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    user_id: i64,
    month_text: &str,
    sequence: i32,
    computation: &TaxComputation,
) -> laravel::Result<i64> {
    let computed = serde_json::to_string(computation).map_err(|_| laravel::abort(500))?;
    tx.query(
        "INSERT INTO tax_period_confirmations (firm_id, period_month, sequence, regime, basis, rule_version,
                    profile_revision, gross_revenue_cents, estimated_cents, credits_cents, net_due_cents, computed,
                    computed_sha256, confirmed_by_user_id)
                 VALUES ($1, $2::date, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12::jsonb, $13, $14) RETURNING id",
    )
    .bind(firm_id)
    .bind(month_text)
    .bind(sequence)
    .bind(&computation.regime)
    .bind(&computation.basis)
    .bind(&computation.rule_version)
    .bind(computation.profile_revision)
    .bind(computation.gross_revenue_cents)
    .bind(computation.estimated_cents)
    .bind(computation.credits_applied_cents)
    .bind(computation.net_due_cents)
    .bind(&computed)
    .bind(computation.digest())
    .bind(user_id)
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(500))
}

// ---------------------------------------------------------------------------------------------------------------------
// Export and member removal
// ---------------------------------------------------------------------------------------------------------------------

pub const TRIBUTE_LABELS: [(&str, &str); 9] = [
    ("das", "DAS (Simples Nacional)"),
    ("irpj", "IRPJ"),
    ("irpj_adicional", "Adicional de IRPJ"),
    ("csll", "CSLL"),
    ("cbs", "CBS"),
    ("ibs", "IBS"),
    // Only in months confirmed before the rules of 2027.
    ("pis", "PIS"),
    ("cofins", "COFINS"),
    ("iss", "ISS"),
];

const MONTH_CSV_HEADER: &str = "periodo,regime,base_reconhecimento,tributo,base_centavos,aliquota_ppm,estimado_centavos,credito_retencoes_centavos,liquido_centavos,vencimento,situacao,aviso\r\n";

/// CSV of the month's computation, in cents. Every text cell goes through the formula-neutralising cell writer.
pub async fn month_csv(firm_id: i64, month: Date) -> laravel::Result<(String, usize)> {
    let Some(computation) = estimate(firm_id, month).await?.computation else {
        return Ok((
            format!("{MONTH_CSV_HEADER}{}", closed_without_estimate_csv_row(month)),
            1,
        ));
    };
    let latest = confirmations(firm_id, month).await?.into_iter().next();
    let conferido = confirmation_status(latest.as_ref(), &computation);
    let mut csv = String::from(MONTH_CSV_HEADER);
    for line in &computation.lines {
        push_tribute_csv_row(&mut csv, &computation, line, &conferido);
    }
    if let Some(reason) = computation.not_calculated.as_deref() {
        push_not_calculated_csv_row(&mut csv, &computation, &conferido, reason);
        return Ok((csv, 1));
    }
    Ok((csv, computation.lines.len()))
}

/// The month was closed while the firm had no estimate (Carnê-Leão). A regime chosen later does not change it.
fn closed_without_estimate_csv_row(month: Date) -> String {
    let cell = crate::services::export_guard::csv_cell;
    let period = cell(&super::month_label(month));
    let note = cell("o mês foi fechado sem estimativa de impostos para o escritório");
    format!(
        "{period},,,{},,,,,,,{},{note}\r\n",
        cell("sem estimativa"),
        cell("mês fechado")
    )
}

fn confirmation_status(latest: Option<&ConfirmationRow>, computation: &TaxComputation) -> String {
    match latest {
        Some(row) if computation.not_calculated.is_some() => format!("conferido anteriormente #{}", row.sequence),
        Some(row) if row.computed_sha256 == computation.digest() => format!("conferido #{}", row.sequence),
        Some(row) => format!("alterado após conferência #{}", row.sequence),
        None => "não conferido".to_owned(),
    }
}

fn push_tribute_csv_row(csv: &mut String, computation: &TaxComputation, line: &super::TaxLine, conferido: &str) {
    let cell = crate::services::export_guard::csv_cell;
    let label = TRIBUTE_LABELS
        .iter()
        .find(|(code, _)| *code == line.tribute)
        .map_or(line.tribute.as_str(), |(_, label)| *label);
    csv.push_str(&format!(
        "{},{},{},{},{},{},{},{},{},{},{},{}\r\n",
        cell(&computation.period),
        cell(&computation.regime),
        cell(computation.basis_of(line)),
        cell(label),
        line.base_cents,
        line.rate_ppm,
        line.estimated_cents,
        line.credit_cents,
        line.net_due_cents,
        cell(line.due_on.as_deref().unwrap_or("")),
        cell(conferido),
        cell("estimativa — confirme com seu contador"),
    ));
}

fn push_not_calculated_csv_row(csv: &mut String, computation: &TaxComputation, conferido: &str, reason: &str) {
    let cell = crate::services::export_guard::csv_cell;
    let note = match reason {
        "simples_ibs_fora_do_das" => "IBS fora do DAS (opção 2): não calculado pelo ActaZ",
        "simples_ibscbs_fora_do_das" => "IBS e CBS fora do DAS (opção 3): não calculado pelo ActaZ",
        _ => "o ActaZ não calcula este mês",
    };
    csv.push_str(&format!(
        "{},{},{},{},,,,,,,{},{}\r\n",
        cell(&computation.period),
        cell(&computation.regime),
        cell(&computation.basis),
        cell("não calculado"),
        cell(conferido),
        cell(note),
    ));
}

/// Member removal: the user id leaves the profile and the snapshots, which keep a pseudonym instead.
pub async fn pseudonymize_member_in(firm_id: i64, user_id: i64, pseudonym: &str) -> laravel::Result<()> {
    db::query!(
        "UPDATE firm_tax_profiles SET updated_by_user_id = NULL WHERE firm_id = {firm_id} AND updated_by_user_id = {user_id}"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE tax_period_confirmations SET confirmed_by_user_id = NULL, confirmed_by_pseudonym = {pseudonym}
         WHERE firm_id = {firm_id} AND confirmed_by_user_id = {user_id}"
    )
    .update()
    .await?;
    Ok(())
}

/// Parses a percentage typed by a member ("5", "2,5", "0.65") into basis points. At most two decimals, 0–100 %.
pub fn parse_percent_bps(value: &str) -> Option<i32> {
    let value = value.trim().trim_end_matches('%').trim().replace(',', ".");
    let (whole, fraction) = value.split_once('.').unwrap_or((value.as_str(), ""));
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || fraction.len() > 2
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let fraction_bps = match fraction.len() {
        0 => 0,
        1 => fraction.parse::<i32>().ok()?.checked_mul(10)?,
        _ => fraction.parse::<i32>().ok()?,
    };
    whole
        .parse::<i32>()
        .ok()?
        .checked_mul(100)?
        .checked_add(fraction_bps)
        .filter(|bps| (0..=10_000).contains(bps))
}
