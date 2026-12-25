use super::*;
use laravel::time::civil::Date;

/// The terms in force for a case: its latest version already effective.
#[derive(Debug, Clone, Serialize, FromRow)]
pub struct CurrentTerms {
    pub legal_case_id: i64,
    pub fee_kind: String,
    pub amount_cents: Option<i64>,
    pub success_bps: Option<i32>,
    pub minimum_cents: Option<i64>,
}

/// The terms in force on `on`, one row per case of the firm. No reference or clause is read.
pub async fn current_terms(firm_id: i64, on: Date) -> laravel::Result<Vec<CurrentTerms>> {
    db::query!(
        "SELECT DISTINCT ON (legal_case_id) legal_case_id,fee_kind,amount_cents,success_bps,minimum_cents
         FROM case_fee_agreements WHERE firm_id={firm_id} AND effective_on<={on}::date
         ORDER BY legal_case_id,version DESC,id DESC"
    )
    .select_as::<CurrentTerms>()
    .await
}

pub async fn agreements(firm_id: i64, case_id: i64) -> laravel::Result<Vec<FeeAgreement>> {
    let rows = db::query!(
        "SELECT id,legal_case_id,client_contact_id,version,fee_kind,amount_cents,success_bps,minimum_cents,
            contract_reference_encrypted AS contract_reference,contract_reference_date::text AS contract_reference_date,
            contract_filed_on::text AS contract_filed_on,retention_clause_encrypted AS retention_clause,
            effective_on::text AS effective_on,supersedes_id,adds_to_previous
         FROM case_fee_agreements WHERE firm_id={firm_id} AND legal_case_id={case_id}
         ORDER BY version DESC,id DESC"
    )
    .select_as::<StoredAgreement>()
    .await?;
    rows.into_iter().map(agreement_from_row).collect()
}

pub async fn agreement(firm_id: i64, agreement_id: i64) -> laravel::Result<FeeAgreement> {
    let row = db::query!(
        "SELECT id,legal_case_id,client_contact_id,version,fee_kind,amount_cents,success_bps,minimum_cents,
            contract_reference_encrypted AS contract_reference,contract_reference_date::text AS contract_reference_date,
            contract_filed_on::text AS contract_filed_on,retention_clause_encrypted AS retention_clause,
            effective_on::text AS effective_on,supersedes_id,adds_to_previous FROM case_fee_agreements
         WHERE firm_id={firm_id} AND id={agreement_id}"
    )
    .select_one_as::<StoredAgreement>()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    agreement_from_row(row)
}

/// Read the encrypted contractual retention clause for the client-funds integration (#134).
pub async fn retention_clause(firm_id: i64, agreement_id: i64) -> laravel::Result<Option<String>> {
    let value = db::query!(
        "SELECT retention_clause_encrypted FROM case_fee_agreements WHERE firm_id={firm_id} AND id={agreement_id}"
    )
    .scalar::<Option<Encrypted<String>>>()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    Ok(value.map(|text| text.as_str().to_owned()))
}

/// Re-encrypt case-fee references after APP_KEY rotation; plaintext remains internal to this service.
pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        tx.query("SELECT set_config('actaz.case_fee_key_rotation','on',true)")
            .statement()
            .await?;
        let mut changed = rotate_agreements_and_events(tx).await?;
        changed += rotate_event_side_tables(tx).await?;
        Ok(changed)
    })
    .await
}

/// Rotates the agreement contract/retention references and the event evidence/cancel reasons.
async fn rotate_agreements_and_events(tx: &mut Transaction<'_>) -> laravel::Result<u64> {
    let mut changed = rotate_two_columns(
        tx,
        "SELECT id,firm_id,contract_reference_encrypted,retention_clause_encrypted FROM case_fee_agreements ORDER BY id FOR UPDATE",
        "UPDATE case_fee_agreements SET contract_reference_encrypted=COALESCE($1,contract_reference_encrypted),retention_clause_encrypted=COALESCE($2,retention_clause_encrypted) WHERE firm_id=$3 AND id=$4",
    )
    .await?;
    changed += rotate_two_columns(
        tx,
        "SELECT id,firm_id,evidence_reference_encrypted,cancel_reason_encrypted FROM case_fee_events ORDER BY id FOR UPDATE",
        "UPDATE case_fee_events SET evidence_reference_encrypted=COALESCE($1,evidence_reference_encrypted),cancel_reason_encrypted=COALESCE($2,cancel_reason_encrypted) WHERE firm_id=$3 AND id=$4",
    )
    .await?;
    Ok(changed)
}

/// Rotates the transition evidence, split signatures, reciprocal evidence and destaque lifting references.
async fn rotate_event_side_tables(tx: &mut Transaction<'_>) -> laravel::Result<u64> {
    let mut changed = rotate_single_column(
        tx,
        "SELECT id,firm_id,evidence_reference_encrypted FROM case_fee_event_transitions ORDER BY id FOR UPDATE",
        "UPDATE case_fee_event_transitions SET evidence_reference_encrypted=$1 WHERE firm_id=$2 AND id=$3",
    )
    .await?;
    changed += rotate_single_column(
        tx,
        "SELECT id,firm_id,signed_reference_encrypted FROM sucumbencia_split_agreements ORDER BY id FOR UPDATE",
        "UPDATE sucumbencia_split_agreements SET signed_reference_encrypted=$1 WHERE firm_id=$2 AND id=$3",
    )
    .await?;
    changed += rotate_single_column(
        tx,
        "SELECT id,firm_id,evidence_reference_encrypted FROM case_fee_reciprocal_obligations ORDER BY id FOR UPDATE",
        "UPDATE case_fee_reciprocal_obligations SET evidence_reference_encrypted=$1 WHERE firm_id=$2 AND id=$3",
    )
    .await?;
    changed += rotate_single_column(
        tx,
        "SELECT id,firm_id,lifting_reference_encrypted FROM case_fee_destaque_requests ORDER BY id FOR UPDATE",
        "UPDATE case_fee_destaque_requests SET lifting_reference_encrypted=$1 WHERE firm_id=$2 AND id=$3",
    )
    .await?;
    Ok(changed)
}

/// Re-encrypts one nullable column selected as `(id, firm_id, value)`; returns how many values changed.
async fn rotate_single_column(
    tx: &mut Transaction<'_>,
    select: &'static str,
    update: &'static str,
) -> laravel::Result<u64> {
    let rows = tx
        .query(select)
        .select_as::<(i64, i64, Option<Encrypted<String>>)>()
        .await?;
    let mut changed = 0;
    for (id, firm_id, value) in rows {
        if let Some(value) = value.filter(|value| value.uses_previous_key()) {
            tx.query(update)
                .bind(crypt::encrypt_string(value.as_str())?)
                .bind(firm_id)
                .bind(id)
                .update()
                .await?;
            changed += 1;
        }
    }
    Ok(changed)
}

/// Re-encrypts two nullable columns selected as `(id, firm_id, first, second)`; a row is updated only when one changed.
async fn rotate_two_columns(
    tx: &mut Transaction<'_>,
    select: &'static str,
    update: &'static str,
) -> laravel::Result<u64> {
    let rows = tx
        .query(select)
        .select_as::<(i64, i64, Option<Encrypted<String>>, Option<Encrypted<String>>)>()
        .await?;
    let mut changed = 0;
    for (id, firm_id, first, second) in rows {
        let first = reencrypt_if_stale(first)?;
        let second = reencrypt_if_stale(second)?;
        if first.is_some() || second.is_some() {
            changed += u64::from(first.is_some()) + u64::from(second.is_some());
            tx.query(update)
                .bind(first)
                .bind(second)
                .bind(firm_id)
                .bind(id)
                .update()
                .await?;
        }
    }
    Ok(changed)
}

/// Returns the value re-encrypted under the current key when it still uses the previous one.
fn reencrypt_if_stale(value: Option<Encrypted<String>>) -> laravel::Result<Option<String>> {
    value
        .filter(|value| value.uses_previous_key())
        .map(|value| crypt::encrypt_string(value.as_str()))
        .transpose()
}

pub async fn create_agreement(firm_id: i64, input: NewAgreement<'_>) -> laravel::Result<i64> {
    validate_agreement_fields(&input)?;
    let contract = input
        .contract_reference
        .map(str::trim)
        .map(crypt::encrypt_string)
        .transpose()?;
    let retention = input
        .retention_clause
        .map(str::trim)
        .map(crypt::encrypt_string)
        .transpose()?;
    db::transaction(async |tx| create_agreement_tx(tx, firm_id, &input, contract, retention).await).await
}

async fn create_agreement_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: &NewAgreement<'_>,
    contract: Option<String>,
    retention: Option<String>,
) -> laravel::Result<i64> {
    lock_firm(tx, firm_id).await?;
    let case_contact = check_agreement_links(tx, firm_id, input).await?;
    let adds_to_previous = previous_fee_tx(tx, firm_id, input).await?;
    let (version, supersedes) = next_agreement_version(tx, firm_id, input.case_id).await?;
    let id = insert_agreement(
        tx,
        firm_id,
        input,
        AgreementRecord {
            case_contact,
            version,
            supersedes,
            adds_to_previous,
            contract,
            retention,
        },
    )
    .await?;
    audit_tx(
        tx,
        firm_id,
        input.actor_id,
        "finance.case_fee_agreement.created",
        "CaseFeeAgreement",
        id,
        json!({"kind":input.fee_kind,"version":version}),
    )
    .await?;
    Ok(id)
}

/// Checks that the case and client contact match and that the hourly config, dates and member are valid.
async fn check_agreement_links(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: &NewAgreement<'_>,
) -> laravel::Result<Option<i64>> {
    let case_contact = tx
        .query("SELECT contact_id FROM legal_cases WHERE firm_id=$1 AND id=$2 FOR UPDATE")
        .bind(firm_id)
        .bind(input.case_id)
        .scalar::<Option<i64>>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if input.client_contact_id.is_some() && input.client_contact_id != case_contact {
        return Err(laravel::abort(404));
    }
    if let Some(contact_id) = input.client_contact_id {
        require_contact(tx, firm_id, contact_id, "client").await?;
    }
    if let Some(config_id) = input.hourly_config_id {
        ensure_hourly_config(tx, firm_id, input.case_id, config_id).await?;
    }
    validate_agreement_dates(input)?;
    require_member(tx, firm_id, input.membership_id).await?;
    Ok(case_contact)
}

/// Confirms the hourly billing config belongs to the case.
async fn ensure_hourly_config(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    case_id: i64,
    config_id: i64,
) -> laravel::Result<()> {
    tx.query("SELECT id FROM case_billing_configs WHERE firm_id=$1 AND legal_case_id=$2 AND id=$3")
        .bind(firm_id)
        .bind(case_id)
        .bind(config_id)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    Ok(())
}

/// Returns the version after the latest agreement of the case and the id it supersedes.
async fn next_agreement_version(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    case_id: i64,
) -> laravel::Result<(i32, Option<i64>)> {
    let previous = tx.query("SELECT id,version FROM case_fee_agreements WHERE firm_id=$1 AND legal_case_id=$2 ORDER BY version DESC,id DESC LIMIT 1 FOR UPDATE")
        .bind(firm_id).bind(case_id).select_one_as::<(i64,i32)>().await?;
    let version = previous.map_or(1, |row| row.1 + 1);
    let supersedes = previous.map(|row| row.0);
    Ok((version, supersedes))
}

/// Values written by `insert_agreement` besides the validated input.
struct AgreementRecord {
    case_contact: Option<i64>,
    version: i32,
    supersedes: Option<i64>,
    adds_to_previous: Option<bool>,
    contract: Option<String>,
    retention: Option<String>,
}

async fn insert_agreement(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: &NewAgreement<'_>,
    record: AgreementRecord,
) -> laravel::Result<i64> {
    tx.query("INSERT INTO case_fee_agreements(firm_id,legal_case_id,client_contact_id,version,supersedes_id,fee_kind,amount_cents,success_bps,minimum_cents,hourly_config_id,contract_reference_encrypted,contract_reference_date,contract_filed_on,retention_clause_encrypted,effective_on,created_by,adds_to_previous)
            VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12::date,$13::date,$14,$15::date,$16,$17) RETURNING id")
        .bind(firm_id).bind(input.case_id).bind(input.client_contact_id.or(record.case_contact)).bind(record.version).bind(record.supersedes)
        .bind(input.fee_kind).bind(input.amount_cents).bind(input.success_bps).bind(input.minimum_cents).bind(input.hourly_config_id)
        .bind(record.contract).bind(input.contract_reference_date).bind(input.contract_filed_on).bind(record.retention).bind(input.effective_on).bind(input.membership_id).bind(record.adds_to_previous)
        .scalar::<i64>().await?.ok_or_else(|| laravel::abort(500))
}

pub(super) fn agreement_from_row(row: StoredAgreement) -> laravel::Result<FeeAgreement> {
    Ok(FeeAgreement {
        id: row.id,
        legal_case_id: row.legal_case_id,
        client_contact_id: row.client_contact_id,
        version: row.version,
        fee_kind: row.fee_kind,
        amount_cents: row.amount_cents.map(|n| n.to_string()),
        success_bps: row.success_bps,
        minimum_cents: row.minimum_cents.map(|n| n.to_string()),
        contract_reference: row.contract_reference.map(|s| s.as_str().to_owned()),
        contract_reference_date: row.contract_reference_date,
        contract_filed_on: row.contract_filed_on,
        has_retention_clause: row.retention_clause.is_some(),
        effective_on: row.effective_on,
        supersedes_id: row.supersedes_id,
        adds_to_previous: row.adds_to_previous,
    })
}

pub(super) fn validate_agreement_fields(input: &NewAgreement<'_>) -> laravel::Result<()> {
    let valid = match input.fee_kind {
        "contratual_fixo" | "contratual_mensal" => {
            input.amount_cents.is_some_and(|n| n > 0) && input.success_bps.is_none() && input.minimum_cents.is_none()
        }
        "exito" => {
            input.success_bps.is_some_and(|n| (1..=10000).contains(&n))
                && input.amount_cents.is_none()
                && input.minimum_cents.is_none_or(|n| n > 0)
        }
        "hora" => {
            input.hourly_config_id.is_some()
                && input.amount_cents.is_none()
                && input.success_bps.is_none()
                && input.minimum_cents.is_none()
        }
        _ => false,
    };
    if !valid
        || input
            .contract_reference
            .is_some_and(|s| s.trim().is_empty() || s.chars().count() > 120)
        || input.retention_clause.is_some_and(|s| s.chars().count() > 500)
        || input.contract_reference.is_some() != input.contract_reference_date.is_some()
    {
        return Err(field_error(
            "fee_kind",
            "Revise o tipo, o valor e as referências do contrato.",
        ));
    }
    Ok(())
}

pub(super) fn validate_agreement_dates(input: &NewAgreement<'_>) -> laravel::Result<()> {
    if !valid_date(input.effective_on)
        || input.contract_reference_date.is_some_and(|date| !valid_date(date))
        || input.contract_filed_on.is_some_and(|date| !valid_date(date))
    {
        return Err(field_error(
            "effective_on",
            "Informe datas válidas para o acordo de honorários.",
        ));
    }
    Ok(())
}

pub(super) fn valid_date(value: &str) -> bool {
    value.parse::<laravel::time::civil::Date>().is_ok()
}
