use super::*;

pub async fn agreements(firm_id: i64, case_id: i64) -> laravel::Result<Vec<FeeAgreement>> {
    let rows = db::query!(
        "SELECT id,legal_case_id,client_contact_id,version,fee_kind,amount_cents,success_bps,minimum_cents,
            contract_reference_encrypted AS contract_reference,contract_reference_date::text AS contract_reference_date,
            contract_filed_on::text AS contract_filed_on,retention_clause_encrypted AS retention_clause,
            effective_on::text AS effective_on,supersedes_id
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
            effective_on::text AS effective_on,supersedes_id FROM case_fee_agreements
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
        tx.query("SELECT set_config('actaz.case_fee_key_rotation','on',true)").statement().await?;
        let mut changed=0;
        let agreements=tx.query("SELECT id,firm_id,contract_reference_encrypted,retention_clause_encrypted FROM case_fee_agreements ORDER BY id FOR UPDATE")
            .select_as::<(i64,i64,Option<Encrypted<String>>,Option<Encrypted<String>>)>().await?;
        for (id,firm_id,reference,retention) in agreements {
            let reference=if let Some(value)=reference.filter(|value|value.uses_previous_key()){changed+=1;Some(crypt::encrypt_string(value.as_str())?)}else{None};
            let retention=if let Some(value)=retention.filter(|value|value.uses_previous_key()){changed+=1;Some(crypt::encrypt_string(value.as_str())?)}else{None};
            if reference.is_some()||retention.is_some(){tx.query("UPDATE case_fee_agreements SET contract_reference_encrypted=COALESCE($1,contract_reference_encrypted),retention_clause_encrypted=COALESCE($2,retention_clause_encrypted) WHERE firm_id=$3 AND id=$4")
                .bind(reference).bind(retention).bind(firm_id).bind(id).update().await?;}
        }
        let events=tx.query("SELECT id,firm_id,evidence_reference_encrypted,cancel_reason_encrypted FROM case_fee_events ORDER BY id FOR UPDATE")
            .select_as::<(i64,i64,Option<Encrypted<String>>,Option<Encrypted<String>>)>().await?;
        for (id,firm_id,evidence,reason) in events {
            let evidence=if let Some(value)=evidence.filter(|value|value.uses_previous_key()){changed+=1;Some(crypt::encrypt_string(value.as_str())?)}else{None};
            let reason=if let Some(value)=reason.filter(|value|value.uses_previous_key()){changed+=1;Some(crypt::encrypt_string(value.as_str())?)}else{None};
            if evidence.is_some()||reason.is_some(){tx.query("UPDATE case_fee_events SET evidence_reference_encrypted=COALESCE($1,evidence_reference_encrypted),cancel_reason_encrypted=COALESCE($2,cancel_reason_encrypted) WHERE firm_id=$3 AND id=$4")
                .bind(evidence).bind(reason).bind(firm_id).bind(id).update().await?;}
        }
        let transitions=tx.query("SELECT id,firm_id,evidence_reference_encrypted FROM case_fee_event_transitions ORDER BY id FOR UPDATE")
            .select_as::<(i64,i64,Option<Encrypted<String>>)>().await?;
        for (id,firm_id,value) in transitions {
            if let Some(value)=value.filter(|value|value.uses_previous_key()){tx.query("UPDATE case_fee_event_transitions SET evidence_reference_encrypted=$1 WHERE firm_id=$2 AND id=$3")
                .bind(crypt::encrypt_string(value.as_str())?).bind(firm_id).bind(id).update().await?;changed+=1;}
        }
        let splits=tx.query("SELECT id,firm_id,signed_reference_encrypted FROM sucumbencia_split_agreements ORDER BY id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>)>().await?;
        for (id,firm_id,value) in splits {
            if value.uses_previous_key(){tx.query("UPDATE sucumbencia_split_agreements SET signed_reference_encrypted=$1 WHERE firm_id=$2 AND id=$3")
                .bind(crypt::encrypt_string(value.as_str())?).bind(firm_id).bind(id).update().await?;changed+=1;}
        }
        let reciprocal=tx.query("SELECT id,firm_id,evidence_reference_encrypted FROM case_fee_reciprocal_obligations ORDER BY id FOR UPDATE")
            .select_as::<(i64,i64,Option<Encrypted<String>>)>().await?;
        for (id,firm_id,value) in reciprocal {
            if let Some(value)=value.filter(|value|value.uses_previous_key()){tx.query("UPDATE case_fee_reciprocal_obligations SET evidence_reference_encrypted=$1 WHERE firm_id=$2 AND id=$3")
                .bind(crypt::encrypt_string(value.as_str())?).bind(firm_id).bind(id).update().await?;changed+=1;}
        }
        let requests=tx.query("SELECT id,firm_id,lifting_reference_encrypted FROM case_fee_destaque_requests ORDER BY id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>)>().await?;
        for (id,firm_id,value) in requests {
            if value.uses_previous_key(){tx.query("UPDATE case_fee_destaque_requests SET lifting_reference_encrypted=$1 WHERE firm_id=$2 AND id=$3")
                .bind(crypt::encrypt_string(value.as_str())?).bind(firm_id).bind(id).update().await?;changed+=1;}
        }
        Ok(changed)
    }).await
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
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        let case_contact = tx.query("SELECT contact_id FROM legal_cases WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id).bind(input.case_id).scalar::<Option<i64>>().await?.ok_or_else(|| laravel::abort(404))?;
        if input.client_contact_id.is_some() && input.client_contact_id != case_contact {
            return Err(laravel::abort(404));
        }
        if let Some(contact_id) = input.client_contact_id {
            require_contact(tx, firm_id, contact_id, "client").await?;
        }
        if let Some(config_id) = input.hourly_config_id {
            tx.query("SELECT id FROM case_billing_configs WHERE firm_id=$1 AND legal_case_id=$2 AND id=$3")
                .bind(firm_id).bind(input.case_id).bind(config_id)
                .select_as::<(i64,)>().await?.first().ok_or_else(||laravel::abort(404))?;
        }
        validate_agreement_dates(&input)?;
        require_member(tx, firm_id, input.membership_id).await?;
        let previous = tx.query("SELECT id,version FROM case_fee_agreements WHERE firm_id=$1 AND legal_case_id=$2 ORDER BY version DESC,id DESC LIMIT 1 FOR UPDATE")
            .bind(firm_id).bind(input.case_id).select_one_as::<(i64,i32)>().await?;
        let version = previous.map_or(1, |row| row.1 + 1);
        let supersedes = previous.map(|row| row.0);
        let id = tx.query("INSERT INTO case_fee_agreements(firm_id,legal_case_id,client_contact_id,version,supersedes_id,fee_kind,amount_cents,success_bps,minimum_cents,hourly_config_id,contract_reference_encrypted,contract_reference_date,contract_filed_on,retention_clause_encrypted,effective_on,created_by)
            VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12::date,$13::date,$14,$15::date,$16) RETURNING id")
            .bind(firm_id).bind(input.case_id).bind(input.client_contact_id.or(case_contact)).bind(version).bind(supersedes)
            .bind(input.fee_kind).bind(input.amount_cents).bind(input.success_bps).bind(input.minimum_cents).bind(input.hourly_config_id)
            .bind(contract).bind(input.contract_reference_date).bind(input.contract_filed_on).bind(retention).bind(input.effective_on).bind(input.membership_id)
            .scalar::<i64>().await?.ok_or_else(||laravel::abort(500))?;
        audit_tx(tx,firm_id,input.actor_id,"finance.case_fee_agreement.created","CaseFeeAgreement",id,json!({"kind":input.fee_kind,"version":version})).await?;
        Ok(id)
    }).await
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
