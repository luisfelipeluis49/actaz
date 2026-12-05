//! Fee agreements, recognition events, and sucumbência ownership for case fees (#42).
use laravel::crypt::{self, Encrypted};
use laravel::db::{self, AnyTransaction, FromRow};
use laravel::validation::InvalidInput;
use serde::Serialize;
use serde_json::json;

use super::finance::{self, NewSettlement, NewTitle};

#[derive(Debug, Serialize)]
pub struct FeeAgreement {
    pub id: i64,
    pub legal_case_id: i64,
    pub client_contact_id: Option<i64>,
    pub version: i32,
    pub fee_kind: String,
    pub amount_cents: Option<String>,
    pub success_bps: Option<i32>,
    pub minimum_cents: Option<String>,
    pub contract_reference: Option<String>,
    pub contract_reference_date: Option<String>,
    pub contract_filed_on: Option<String>,
    pub has_retention_clause: bool,
    pub effective_on: String,
    pub supersedes_id: Option<i64>,
}

#[derive(FromRow)]
struct StoredAgreement {
    id: i64,
    legal_case_id: i64,
    client_contact_id: Option<i64>,
    version: i32,
    fee_kind: String,
    amount_cents: Option<i64>,
    success_bps: Option<i32>,
    minimum_cents: Option<i64>,
    contract_reference: Option<Encrypted<String>>,
    contract_reference_date: Option<String>,
    contract_filed_on: Option<String>,
    retention_clause: Option<Encrypted<String>>,
    effective_on: String,
    supersedes_id: Option<i64>,
}

#[derive(Debug, Serialize, FromRow)]
pub struct FeeEvent {
    pub id: i64,
    pub legal_case_id: i64,
    pub case_reference: String,
    pub agreement_id: Option<i64>,
    pub event_kind: String,
    pub amount_cents: String,
    pub stage: String,
    pub recognition_on: String,
    pub client_contact_id: Option<i64>,
    pub opposing_contact_id: Option<i64>,
    pub responsible_membership_id: Option<i64>,
    pub receivable_title_id: Option<i64>,
    pub settlement_id: Option<i64>,
}

#[derive(Debug, Serialize, FromRow)]
pub struct FeeTransition {
    pub id: i64,
    pub event_id: i64,
    pub from_stage: Option<String>,
    pub to_stage: String,
    pub transitioned_on: String,
    pub evidence_reference: Option<String>,
}

#[derive(FromRow)]
struct StoredTransition {
    id: i64,
    event_id: i64,
    from_stage: Option<String>,
    to_stage: String,
    transitioned_on: String,
    evidence_reference: Option<Encrypted<String>>,
}

#[derive(Debug, Serialize, FromRow)]
pub struct SplitAgreement {
    pub id: i64,
    pub member_id: i64,
    pub member_name: String,
    pub vinculo: String,
    pub firm_bps: i32,
    pub lawyer_bps: i32,
    pub signed_reference: String,
    pub valid_from: String,
    pub valid_until: Option<String>,
}

#[derive(Debug, Serialize, FromRow)]
pub struct DistributionSummary {
    pub event_id: i64,
    pub legal_case_id: i64,
    pub case_reference: String,
    pub event_kind: String,
    pub stage: String,
    pub owner_kind: String,
    pub category_code: String,
    pub finance_title_id: Option<i64>,
    pub amount_cents: String,
    pub member_name: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct DestaqueRequest {
    pub id: i64,
    pub agreement_id: i64,
    pub event_id: i64,
    pub status: String,
    pub lifting_reference: String,
    pub ended_mandate_confirmed: bool,
}

#[derive(FromRow)]
struct StoredDestaqueRequest {
    id: i64,
    agreement_id: i64,
    event_id: i64,
    status: String,
    lifting_reference: Encrypted<String>,
    ended_mandate_confirmed: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct DestaqueWarnings {
    pub ended_mandate: bool,
    pub issuance_already_recorded: bool,
}

#[derive(FromRow)]
struct StoredSplit {
    id: i64,
    member_id: i64,
    member_name: String,
    vinculo: String,
    firm_bps: i32,
    lawyer_bps: i32,
    signed_reference: Encrypted<String>,
    valid_from: String,
    valid_until: Option<String>,
}

pub struct NewAgreement<'a> {
    pub case_id: i64,
    pub client_contact_id: Option<i64>,
    pub fee_kind: &'a str,
    pub amount_cents: Option<i64>,
    pub success_bps: Option<i32>,
    pub minimum_cents: Option<i64>,
    pub hourly_config_id: Option<i64>,
    pub contract_reference: Option<&'a str>,
    pub contract_reference_date: Option<&'a str>,
    pub contract_filed_on: Option<&'a str>,
    pub retention_clause: Option<&'a str>,
    pub effective_on: &'a str,
    pub membership_id: i64,
    pub actor_id: i64,
}

pub struct NewFeeEvent<'a> {
    pub case_id: i64,
    pub agreement_id: Option<i64>,
    pub kind: &'a str,
    pub amount_cents: i64,
    pub recognition_on: &'a str,
    pub client_contact_id: Option<i64>,
    pub opposing_contact_id: Option<i64>,
    pub responsible_membership_id: Option<i64>,
    pub evidence_reference: Option<&'a str>,
    pub membership_id: i64,
    pub actor_id: i64,
}

pub struct NewSplitAgreement<'a> {
    pub member_id: i64,
    pub firm_bps: i32,
    pub lawyer_bps: i32,
    pub signed_reference: &'a str,
    pub valid_from: &'a str,
    pub valid_until: Option<&'a str>,
    pub membership_id: i64,
    pub actor_id: i64,
}

pub struct NewReciprocal<'a> {
    pub case_id: i64,
    pub opposing_contact_id: i64,
    pub amount_to_firm_cents: i64,
    pub amount_from_client_cents: i64,
    pub recorded_on: &'a str,
    pub evidence_reference: Option<&'a str>,
    pub membership_id: i64,
    pub actor_id: i64,
}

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
    validate_agreement(&input)?;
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

pub async fn events(firm_id: i64, case_id: i64) -> laravel::Result<Vec<FeeEvent>> {
    db::query!(
        "SELECT e.id,e.legal_case_id,CASE WHEN lc.is_sealed THEN 'Processo restrito' ELSE COALESCE(lc.case_number,lc.title) END AS case_reference,
            e.agreement_id,e.event_kind,e.amount_cents::text AS amount_cents,e.stage,e.recognition_on::text AS recognition_on,
            e.client_contact_id,e.opposing_contact_id,e.responsible_membership_id,e.receivable_title_id,e.settlement_id
         FROM case_fee_events e JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
         WHERE e.firm_id={firm_id} AND e.legal_case_id={case_id} ORDER BY e.recognition_on,e.id"
    ).select_as::<FeeEvent>().await
}

pub async fn reciprocal_obligations(firm_id: i64, case_id: i64) -> laravel::Result<Vec<serde_json::Value>> {
    let rows=db::query!("SELECT r.id,r.event_id,r.amount_cents::text AS amount_cents,r.recorded_on::text AS recorded_on,c.name AS client_name,
        CASE WHEN lc.is_sealed THEN 'Processo restrito' ELSE COALESCE(lc.case_number,lc.title) END AS case_reference
        FROM case_fee_reciprocal_obligations r JOIN case_fee_events e ON e.firm_id=r.firm_id AND e.id=r.event_id
        JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
        JOIN contacts c ON c.firm_id=r.firm_id AND c.id=r.client_contact_id
        WHERE r.firm_id={firm_id} AND e.legal_case_id={case_id} ORDER BY r.recorded_on,r.id")
        .select_as::<(i64,i64,String,String,String,String)>().await?;
    Ok(rows.into_iter().map(|(id,event_id,amount_cents,recorded_on,client_name,case_reference)|
        json!({"id":id,"event_id":event_id,"amount_cents":amount_cents,"recorded_on":recorded_on,"client_name":client_name,"case_reference":case_reference})).collect())
}

pub async fn create_reciprocal(firm_id: i64, input: NewReciprocal<'_>) -> laravel::Result<i64> {
    if input.amount_to_firm_cents <= 0
        || input.amount_from_client_cents <= 0
        || !valid_date(input.recorded_on)
        || input.evidence_reference.is_some_and(|s| s.chars().count() > 120)
    {
        return Err(field_error(
            "amount_to_firm_brl",
            "Informe separadamente dois valores positivos. A sucumbência recíproca não pode ser compensada.",
        ));
    }
    let evidence = input
        .evidence_reference
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(crypt::encrypt_string)
        .transpose()?;
    db::transaction(async |tx|{
        lock_firm(tx,firm_id).await?;
        let client=tx.query("SELECT contact_id FROM legal_cases WHERE firm_id=$1 AND id=$2 FOR UPDATE").bind(firm_id).bind(input.case_id).scalar::<Option<i64>>().await?.ok_or_else(||laravel::abort(404))?.ok_or_else(||laravel::abort(422))?;
        require_member(tx,firm_id,input.membership_id).await?;
        require_contact(tx,firm_id,client,"client").await?;
        require_contact(tx,firm_id,input.opposing_contact_id,"any").await?;
        let event=tx.query("INSERT INTO case_fee_events(firm_id,legal_case_id,event_kind,amount_cents,recognition_on,opposing_contact_id,evidence_reference_encrypted,created_by)
            VALUES($1,$2,'sucumbencia',$3,$4::date,$5,$6,$7) RETURNING id").bind(firm_id).bind(input.case_id).bind(input.amount_to_firm_cents)
            .bind(input.recorded_on).bind(input.opposing_contact_id).bind(evidence).bind(input.membership_id).scalar::<i64>().await?.ok_or_else(||laravel::abort(500))?;
        tx.query("INSERT INTO case_fee_reciprocal_obligations(firm_id,event_id,client_contact_id,amount_cents,recorded_on,evidence_reference_encrypted,created_by)
            VALUES($1,$2,$3,$4,$5::date,$6,$7)").bind(firm_id).bind(event).bind(client).bind(input.amount_from_client_cents).bind(input.recorded_on)
            .bind(input.evidence_reference.map(str::trim).filter(|v|!v.is_empty()).map(crypt::encrypt_string).transpose()?).bind(input.membership_id).insert().await?;
        record_transition(tx,firm_id,event,None,"previsao_condicional",input.recorded_on,input.evidence_reference,input.membership_id).await?;
        audit_tx(tx,firm_id,input.actor_id,"finance.case_fee_reciprocal.created","CaseFeeEvent",event,json!({"kind":"sucumbencia_reciproca"})).await?;
        Ok(event)
    }).await
}

pub async fn destaque_requests(firm_id: i64, case_id: i64) -> laravel::Result<Vec<DestaqueRequest>> {
    let rows=db::query!("SELECT id,agreement_id,event_id,status,lifting_reference_encrypted AS lifting_reference,ended_mandate_confirmed
        FROM case_fee_destaque_requests WHERE firm_id={firm_id} AND legal_case_id={case_id} ORDER BY id DESC").select_as::<StoredDestaqueRequest>().await?;
    Ok(rows
        .into_iter()
        .map(|row| DestaqueRequest {
            id: row.id,
            agreement_id: row.agreement_id,
            event_id: row.event_id,
            status: row.status,
            lifting_reference: row.lifting_reference.as_str().to_owned(),
            ended_mandate_confirmed: row.ended_mandate_confirmed,
        })
        .collect())
}

pub async fn create_destaque_request(
    firm_id: i64,
    case_id: i64,
    agreement_id: i64,
    event_id: i64,
    reference: &str,
    membership_id: i64,
    actor_id: i64,
) -> laravel::Result<i64> {
    if reference.trim().is_empty() || reference.chars().count() > 120 {
        return Err(field_error(
            "lifting_reference",
            "Informe a referência do levantamento (até 120 caracteres).",
        ));
    }
    let encrypted = crypt::encrypt_string(reference.trim())?;
    db::transaction(async |tx|{
        lock_firm(tx,firm_id).await?;
        tx.query("SELECT id FROM legal_cases WHERE firm_id=$1 AND id=$2 FOR UPDATE").bind(firm_id).bind(case_id).select_as::<(i64,)>().await?.first().ok_or_else(||laravel::abort(404))?;
        require_member(tx,firm_id,membership_id).await?;
        let agreement_kind=tx.query("SELECT fee_kind FROM case_fee_agreements WHERE firm_id=$1 AND legal_case_id=$2 AND id=$3").bind(firm_id).bind(case_id).bind(agreement_id)
            .scalar::<String>().await?.ok_or_else(||laravel::abort(404))?;
        let event=tx.query("SELECT event_kind,agreement_id FROM case_fee_events WHERE firm_id=$1 AND legal_case_id=$2 AND id=$3").bind(firm_id).bind(case_id).bind(event_id)
            .select_one_as::<(String,Option<i64>)>().await?.ok_or_else(||laravel::abort(404))?;
        let compatible=match agreement_kind.as_str() {
            "contratual_fixo"|"contratual_mensal"|"hora" => event.0=="contratual",
            "exito" => event.0=="exito",
            _ => false,
        };
        if !compatible || event.1 != Some(agreement_id) {
            return Err(field_error("event_id","Vincule um evento contratual ao acordo correspondente."));
        }
        let id=tx.query("INSERT INTO case_fee_destaque_requests(firm_id,legal_case_id,agreement_id,event_id,lifting_reference_encrypted,created_by)
            VALUES($1,$2,$3,$4,$5,$6) RETURNING id").bind(firm_id).bind(case_id).bind(agreement_id).bind(event_id).bind(encrypted).bind(membership_id)
            .scalar::<i64>().await?.ok_or_else(||laravel::abort(500))?;
        audit_tx(tx,firm_id,actor_id,"finance.case_fee_destaque.created","CaseFeeDestaqueRequest",id,json!({"kind":"destaque"})).await?;
        Ok(id)
    }).await
}

pub async fn ready_destaque_request(
    firm_id: i64,
    request_id: i64,
    confirm_ended_mandate: bool,
    actor_id: i64,
) -> laravel::Result<DestaqueWarnings> {
    db::transaction(async |tx|{
        lock_firm(tx,firm_id).await?;
        let case_id=tx.query("SELECT legal_case_id FROM case_fee_destaque_requests WHERE firm_id=$1 AND id=$2")
            .bind(firm_id).bind(request_id).scalar::<i64>().await?.ok_or_else(||laravel::abort(404))?;
        tx.query("SELECT id FROM legal_cases WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id).bind(case_id).select_as::<(i64,)>().await?.first().ok_or_else(||laravel::abort(404))?;
        let row=tx.query("SELECT r.legal_case_id,r.agreement_id,r.event_id,r.status,lc.status,
            a.contract_reference_encrypted IS NOT NULL,a.contract_filed_on IS NOT NULL,COALESCE(e.stage,'')
            FROM case_fee_destaque_requests r JOIN legal_cases lc ON lc.firm_id=r.firm_id AND lc.id=r.legal_case_id
            JOIN case_fee_agreements a ON a.firm_id=r.firm_id AND a.id=r.agreement_id
            LEFT JOIN case_fee_events e ON e.firm_id=r.firm_id AND e.id=r.event_id
            WHERE r.firm_id=$1 AND r.id=$2 FOR UPDATE OF r").bind(firm_id).bind(request_id)
            .select_one_as::<(i64,i64,i64,String,String,bool,bool,String)>().await?.ok_or_else(||laravel::abort(404))?;
        if row.3!="rascunho"||!row.5||!row.6{return Err(field_error("stage","Para protocolar, o acordo precisa ter referência escrita assinada e data de juntada aos autos."));}
        let ended=row.4=="closed";
        if ended&&!confirm_ended_mandate{return Err(field_error("confirm_ended_mandate","O mandato foi encerrado. Confirme a necessidade de medida autônoma."));}
        let issued=row.7=="a_receber"||row.7=="receita_realizada";
        tx.query("UPDATE case_fee_destaque_requests SET status='pronto_para_protocolo',ended_mandate_confirmed=$1,updated_at=now() WHERE firm_id=$2 AND id=$3")
            .bind(ended&&confirm_ended_mandate).bind(firm_id).bind(request_id).update().await?;
        audit_tx(tx,firm_id,actor_id,"finance.case_fee_destaque.readied","CaseFeeDestaqueRequest",request_id,json!({"kind":"destaque"})).await?;
        Ok(DestaqueWarnings{ended_mandate:ended,issuance_already_recorded:issued})
    }).await
}

pub async fn protocolar_destaque_request(firm_id: i64, request_id: i64, actor_id: i64) -> laravel::Result<()> {
    db::transaction(async |tx|{
        lock_firm(tx,firm_id).await?;
        let case_id=tx.query("SELECT legal_case_id FROM case_fee_destaque_requests WHERE firm_id=$1 AND id=$2")
            .bind(firm_id).bind(request_id).scalar::<i64>().await?.ok_or_else(||laravel::abort(404))?;
        tx.query("SELECT id FROM legal_cases WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id).bind(case_id).select_as::<(i64,)>().await?.first().ok_or_else(||laravel::abort(404))?;
        tx.query("UPDATE case_fee_destaque_requests SET status='protocolado',updated_at=now() WHERE firm_id=$1 AND id=$2 AND status='pronto_para_protocolo'")
            .bind(firm_id).bind(request_id).update().await?;
        if !tx.query("SELECT EXISTS(SELECT 1 FROM case_fee_destaque_requests WHERE firm_id=$1 AND id=$2 AND status='protocolado')")
            .bind(firm_id).bind(request_id).scalar::<bool>().await?.unwrap_or(false){return Err(laravel::abort(404));}
        audit_tx(tx,firm_id,actor_id,"finance.case_fee_destaque.protocolado","CaseFeeDestaqueRequest",request_id,json!({"kind":"destaque"})).await
    }).await
}

pub async fn transitions(firm_id: i64, event_id: i64) -> laravel::Result<Vec<FeeTransition>> {
    let rows = db::query!("SELECT id,event_id,from_stage,to_stage,transitioned_on::text AS transitioned_on,evidence_reference_encrypted AS evidence_reference
        FROM case_fee_event_transitions WHERE firm_id={firm_id} AND event_id={event_id} ORDER BY id")
        .select_as::<StoredTransition>().await?;
    Ok(rows
        .into_iter()
        .map(|row| FeeTransition {
            id: row.id,
            event_id: row.event_id,
            from_stage: row.from_stage,
            to_stage: row.to_stage,
            transitioned_on: row.transitioned_on,
            evidence_reference: row.evidence_reference.map(|text| text.as_str().to_owned()),
        })
        .collect())
}

pub async fn create_event(firm_id: i64, input: NewFeeEvent<'_>) -> laravel::Result<i64> {
    if !["contratual", "exito", "sucumbencia"].contains(&input.kind)
        || input.amount_cents <= 0
        || !valid_date(input.recognition_on)
        || input.evidence_reference.is_some_and(|s| s.chars().count() > 120)
    {
        return Err(field_error(
            "amount_brl",
            "Informe um valor positivo e o tipo de honorário válido.",
        ));
    }
    let evidence = input
        .evidence_reference
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(crypt::encrypt_string)
        .transpose()?;
    db::transaction(async |tx| {
        lock_firm(tx,firm_id).await?;
        let case_contact = tx.query("SELECT contact_id FROM legal_cases WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id).bind(input.case_id).scalar::<Option<i64>>().await?.ok_or_else(||laravel::abort(404))?;
        require_member(tx,firm_id,input.membership_id).await?;
        if let Some(id)=input.agreement_id {
            let agreement_kind=tx.query("SELECT fee_kind FROM case_fee_agreements WHERE firm_id=$1 AND legal_case_id=$2 AND id=$3")
                .bind(firm_id).bind(input.case_id).bind(id).scalar::<String>().await?.ok_or_else(||laravel::abort(404))?;
            let compatible=match input.kind { "contratual" => ["contratual_fixo","contratual_mensal","hora"].contains(&agreement_kind.as_str()), "exito" => agreement_kind=="exito", "sucumbencia" => false, _=>false };
            if !compatible { return Err(field_error("agreement_id","O acordo não corresponde à natureza do evento.")); }
        }
        for contact in [input.client_contact_id, input.opposing_contact_id].into_iter().flatten() {
            require_contact(tx,firm_id,contact,"any").await?;
        }
        if input.kind != "sucumbencia" && input.client_contact_id.or(case_contact).is_none() {
            return Err(field_error("client_contact_id", "Vincule o cliente ao honorário."));
        }
        if input.kind == "sucumbencia" && input.client_contact_id.is_some() {
            return Err(field_error("client_contact_id", "A sucumbência é vinculada à parte devedora."));
        }
        if let Some(member)=input.responsible_membership_id { require_member(tx,firm_id,member).await?; }
        let id = tx.query("INSERT INTO case_fee_events(firm_id,legal_case_id,agreement_id,event_kind,amount_cents,recognition_on,client_contact_id,opposing_contact_id,responsible_membership_id,evidence_reference_encrypted,created_by)
            VALUES($1,$2,$3,$4,$5,$6::date,$7,$8,$9,$10,$11) RETURNING id")
            .bind(firm_id).bind(input.case_id).bind(input.agreement_id).bind(input.kind).bind(input.amount_cents).bind(input.recognition_on)
            .bind(if input.kind=="sucumbencia" {None} else {input.client_contact_id.or(case_contact)})
            .bind(input.opposing_contact_id).bind(input.responsible_membership_id).bind(evidence).bind(input.membership_id)
            .scalar::<i64>().await?.ok_or_else(||laravel::abort(500))?;
        record_transition(tx,firm_id,id,None,"previsao_condicional",input.recognition_on,input.evidence_reference,input.membership_id).await?;
        audit_tx(tx,firm_id,input.actor_id,"finance.case_fee_event.created","CaseFeeEvent",id,json!({"kind":input.kind,"stage":"previsao_condicional"})).await?;
        Ok(id)
    }).await
}

/// Advance a recognition event. The conditional stage never creates a title; `a_receber` creates exactly one.
#[allow(clippy::too_many_arguments)]
pub async fn transition_event(
    firm_id: i64,
    event_id: i64,
    to_stage: &str,
    transitioned_on: &str,
    evidence_reference: &str,
    cancel_reason: Option<&str>,
    payment_account_id: Option<i64>,
    membership_id: i64,
    actor_id: i64,
) -> laravel::Result<Option<i64>> {
    if !["a_receber", "receita_realizada", "cancelado"].contains(&to_stage)
        || evidence_reference.chars().count() > 120
        || !valid_date(transitioned_on)
    {
        return Err(field_error(
            "stage",
            "Informe uma etapa válida e uma referência com até 120 caracteres.",
        ));
    }
    if to_stage == "cancelado"
        && cancel_reason.is_none_or(|reason| reason.trim().is_empty() || reason.chars().count() > 160)
    {
        return Err(field_error(
            "cancel_reason",
            "Informe o motivo do cancelamento (até 160 caracteres).",
        ));
    }
    let cancellation = cancel_reason.map(str::trim).map(crypt::encrypt_string).transpose()?;
    db::transaction(async |tx| {
        lock_firm(tx,firm_id).await?;
        let case_id=tx.query("SELECT legal_case_id FROM case_fee_events WHERE firm_id=$1 AND id=$2")
            .bind(firm_id).bind(event_id).scalar::<i64>().await?.ok_or_else(||laravel::abort(404))?;
        tx.query("SELECT id FROM legal_cases WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id).bind(case_id).select_as::<(i64,)>().await?.first().ok_or_else(||laravel::abort(404))?;
        require_member(tx,firm_id,membership_id).await?;
        let row=tx.query("SELECT legal_case_id,agreement_id,event_kind,amount_cents,stage,client_contact_id,opposing_contact_id,responsible_membership_id,receivable_title_id,settlement_id
            FROM case_fee_events WHERE firm_id=$1 AND id=$2 FOR UPDATE").bind(firm_id).bind(event_id)
            .select_one_as::<(i64,Option<i64>,String,i64,String,Option<i64>,Option<i64>,Option<i64>,Option<i64>,Option<i64>)>().await?.ok_or_else(||laravel::abort(404))?;
        let (case_id,agreement_id,kind,amount,from,client,opposing,responsible,existing_title,existing_settlement)=row;
        let title_id = match (from.as_str(),to_stage) {
            ("previsao_condicional","a_receber") => {
                let (category_code, due_month)=match kind.as_str(){"contratual"=>("honorarios_contratuais",transitioned_on),"exito"=>("honorarios_exito",transitioned_on),"sucumbencia"=>("honorarios_sucumbencia",transitioned_on),_=>return Err(laravel::abort(422))};
                let category_id=tx.query("SELECT id FROM finance_categories WHERE firm_id=$1 AND code=$2 AND active AND nature='receita'")
                    .bind(firm_id).bind(category_code).scalar::<i64>().await?.ok_or_else(||laravel::abort(422))?;
                let competence=format!("{}-01",&due_month[..7]);
                let description=format!("Honorários advocatícios — Processo/Título nº 0 — Ref. {}/{}",&due_month[5..7],&due_month[..4]);
                let title=finance::create_title_in_transaction(tx,firm_id,NewTitle{kind:"receber",category_id,default_account_id:None,
                    contact_id:if kind=="sucumbencia"{opposing}else{client},legal_case_id:Some(case_id),description:&description,document_number:None,
                    issued_on:transitioned_on,due_on:transitioned_on,competence_month:&competence,amount_cents:amount,installments:1,
                    created_by:membership_id,audit_user_id:actor_id}).await?;
                let final_description=crypt::encrypt_string(&format!("Honorários advocatícios — Processo/Título nº {title} — Ref. {}/{}",&due_month[5..7],&due_month[..4]))?;
                tx.query("UPDATE finance_titles SET description=$1 WHERE firm_id=$2 AND id=$3").bind(final_description).bind(firm_id).bind(title).update().await?;
                Some(title)
            }
            ("a_receber","receita_realizada") => {
                let title=existing_title.ok_or_else(||laravel::abort(422))?;
                let (account_id_from_title,paid_on)=tx.query("SELECT default_account_id, due_on::text FROM finance_titles WHERE firm_id=$1 AND id=$2")
                    .bind(firm_id).bind(title).select_one_as::<(Option<i64>,String)>().await?.ok_or_else(||laravel::abort(404))?;
                let account_id=payment_account_id.or(account_id_from_title).ok_or_else(||field_error("account_id","Selecione uma conta para registrar o recebimento."))?;
                let _=paid_on;
                let entry_id=finance::settle_title_tx(tx,firm_id,title,NewSettlement{account_id,principal_cents:amount,acrescimo_cents:0,desconto_cents:0,paid_on:transitioned_on,created_by:membership_id,audit_user_id:actor_id}).await?;
                let settlement=tx.query("SELECT id FROM finance_title_settlements WHERE firm_id=$1 AND entry_id=$2")
                    .bind(firm_id).bind(entry_id).scalar::<i64>().await?.ok_or_else(||laravel::abort(500))?;
                Some(settlement)
            }
            ("previsao_condicional","cancelado")|("a_receber","cancelado") => {
                if let Some(title_id)=existing_title {
                    finance::cancel_title_in_transaction(tx,firm_id,title_id,cancel_reason.unwrap_or("Cancelamento administrativo"),actor_id).await?;
                }
                None
            },
            _=>return Err(field_error("stage","Essa transição não é permitida.")),
        };
        if to_stage=="receita_realizada" && kind=="sucumbencia" { distribute_sucumbencia(tx,firm_id,event_id,case_id,amount,responsible,transitioned_on,membership_id,actor_id).await?; }
        tx.query("UPDATE case_fee_events SET stage=$1,receivable_title_id=COALESCE($2,receivable_title_id),settlement_id=COALESCE($3,settlement_id),cancel_reason_encrypted=$4,updated_at=now() WHERE firm_id=$5 AND id=$6")
            .bind(to_stage).bind(if to_stage=="a_receber" {title_id} else {existing_title}).bind(if to_stage=="receita_realizada" {title_id} else {existing_settlement})
            .bind(cancellation).bind(firm_id).bind(event_id).update().await?;
        record_transition(tx,firm_id,event_id,Some(&from),to_stage,transitioned_on,evidence_reference.into(),membership_id).await?;
        audit_tx(tx,firm_id,actor_id,"finance.case_fee_event.transitioned","CaseFeeEvent",event_id,json!({"kind":kind,"from":from,"to":to_stage})).await?;
        let _=agreement_id;
        Ok(if to_stage=="a_receber" {title_id} else {None})
    }).await
}

pub async fn split_agreements(firm_id: i64) -> laravel::Result<Vec<SplitAgreement>> {
    let rows = db::query!("SELECT s.id,s.member_id,u.name AS member_name,fu.vinculo,s.firm_bps,s.lawyer_bps,
        s.signed_reference_encrypted AS signed_reference,s.valid_from::text AS valid_from,s.valid_until::text AS valid_until
        FROM sucumbencia_split_agreements s JOIN firm_user fu ON fu.firm_id=s.firm_id AND fu.id=s.member_id
        JOIN users u ON u.id=fu.user_id WHERE s.firm_id={firm_id} ORDER BY s.valid_from DESC,s.id DESC")
        .select_as::<StoredSplit>().await?;
    Ok(rows
        .into_iter()
        .map(|row| SplitAgreement {
            id: row.id,
            member_id: row.member_id,
            member_name: row.member_name,
            vinculo: row.vinculo,
            firm_bps: row.firm_bps,
            lawyer_bps: row.lawyer_bps,
            signed_reference: row.signed_reference.as_str().to_owned(),
            valid_from: row.valid_from,
            valid_until: row.valid_until,
        })
        .collect())
}

pub async fn split_agreement(firm_id: i64, agreement_id: i64) -> laravel::Result<SplitAgreement> {
    let row=db::query!("SELECT s.id,s.member_id,u.name AS member_name,fu.vinculo,s.firm_bps,s.lawyer_bps,
        s.signed_reference_encrypted AS signed_reference,s.valid_from::text AS valid_from,s.valid_until::text AS valid_until
        FROM sucumbencia_split_agreements s JOIN firm_user fu ON fu.firm_id=s.firm_id AND fu.id=s.member_id
        JOIN users u ON u.id=fu.user_id WHERE s.firm_id={firm_id} AND s.id={agreement_id}")
        .select_one_as::<StoredSplit>().await?.ok_or_else(||laravel::abort(404))?;
    Ok(SplitAgreement {
        id: row.id,
        member_id: row.member_id,
        member_name: row.member_name,
        vinculo: row.vinculo,
        firm_bps: row.firm_bps,
        lawyer_bps: row.lawyer_bps,
        signed_reference: row.signed_reference.as_str().to_owned(),
        valid_from: row.valid_from,
        valid_until: row.valid_until,
    })
}

pub async fn sucumbencia_summary(firm_id: i64, user_id: i64) -> laravel::Result<Vec<DistributionSummary>> {
    db::query!("SELECT d.event_id,e.legal_case_id,CASE WHEN lc.is_sealed THEN 'Processo restrito' ELSE COALESCE(lc.case_number,lc.title) END AS case_reference,
        e.event_kind,e.stage,d.owner_kind,d.category_code,d.finance_title_id,d.amount_cents::text AS amount_cents,u.name AS member_name
        FROM case_fee_distributions d JOIN case_fee_events e ON e.firm_id=d.firm_id AND e.id=d.event_id
        JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
        LEFT JOIN firm_user fu ON fu.firm_id=d.firm_id AND fu.id=d.member_id LEFT JOIN users u ON u.id=fu.user_id
        WHERE d.firm_id={firm_id} AND e.event_kind='sucumbencia' AND lc.id IN (
            SELECT visible.id FROM legal_cases visible WHERE visible.firm_id={firm_id}
            AND EXISTS(SELECT 1 FROM firm_user fu JOIN profile_permission pp ON pp.profile_id=fu.profile_id JOIN permissions p ON p.id=pp.permission_id
                WHERE fu.firm_id=visible.firm_id AND fu.user_id={user_id} AND fu.active AND p.key='law.cases.view')
            AND (NOT visible.is_sealed OR EXISTS(SELECT 1 FROM case_members cm WHERE cm.firm_id=visible.firm_id AND cm.legal_case_id=visible.id AND cm.user_id={user_id})
                 OR EXISTS(SELECT 1 FROM firm_user fu JOIN profile_permission pp ON pp.profile_id=fu.profile_id JOIN permissions p ON p.id=pp.permission_id
                    WHERE fu.firm_id=visible.firm_id AND fu.user_id={user_id} AND fu.active AND p.key='law.cases.all.view')
                 OR (NOT visible.strict_seal AND EXISTS(SELECT 1 FROM firm_user fu JOIN profile_permission pp ON pp.profile_id=fu.profile_id JOIN permissions p ON p.id=pp.permission_id
                    WHERE fu.firm_id=visible.firm_id AND fu.user_id={user_id} AND fu.active AND p.key='law.cases.sealed.manage')))
        ) ORDER BY e.recognition_on DESC,e.id DESC,d.id")
        .select_as::<DistributionSummary>().await
}

/// All fee recognition events visible to a finance user, including conditional forecasts without titles.
pub async fn firm_events(firm_id: i64, user_id: i64) -> laravel::Result<Vec<FeeEvent>> {
    db::query!(
        "SELECT e.id,e.legal_case_id,CASE WHEN lc.is_sealed THEN 'Processo restrito' ELSE COALESCE(lc.case_number,lc.title) END AS case_reference,
            e.agreement_id,e.event_kind,e.amount_cents::text AS amount_cents,e.stage,e.recognition_on::text AS recognition_on,
            e.client_contact_id,e.opposing_contact_id,e.responsible_membership_id,e.receivable_title_id,e.settlement_id
         FROM case_fee_events e JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
         WHERE e.firm_id={firm_id}
           AND EXISTS(SELECT 1 FROM firm_user fu JOIN profile_permission pp ON pp.profile_id=fu.profile_id JOIN permissions p ON p.id=pp.permission_id
             WHERE fu.firm_id=e.firm_id AND fu.user_id={user_id} AND fu.active AND p.key='law.cases.view')
           AND (NOT lc.is_sealed OR EXISTS(SELECT 1 FROM case_members cm WHERE cm.firm_id=lc.firm_id AND cm.legal_case_id=lc.id AND cm.user_id={user_id})
             OR EXISTS(SELECT 1 FROM firm_user fu JOIN profile_permission pp ON pp.profile_id=fu.profile_id JOIN permissions p ON p.id=pp.permission_id
               WHERE fu.firm_id=lc.firm_id AND fu.user_id={user_id} AND fu.active AND p.key='law.cases.all.view')
             OR (NOT lc.strict_seal AND EXISTS(SELECT 1 FROM firm_user fu JOIN profile_permission pp ON pp.profile_id=fu.profile_id JOIN permissions p ON p.id=pp.permission_id
               WHERE fu.firm_id=lc.firm_id AND fu.user_id={user_id} AND fu.active AND p.key='law.cases.sealed.manage')))
         ORDER BY e.recognition_on DESC,e.id DESC"
    )
    .select_as::<FeeEvent>()
    .await
}

pub async fn create_split_agreement(firm_id: i64, input: NewSplitAgreement<'_>) -> laravel::Result<i64> {
    if input.firm_bps < 0
        || input.lawyer_bps < 0
        || input.firm_bps + input.lawyer_bps != 10000
        || input.signed_reference.trim().is_empty()
        || input.signed_reference.chars().count() > 120
        || !valid_date(input.valid_from)
        || input.valid_until.is_some_and(|date| !valid_date(date))
    {
        return Err(field_error(
            "firm_bps",
            "As participações devem somar 100% e incluir a referência assinada.",
        ));
    }
    let reference = crypt::encrypt_string(input.signed_reference.trim())?;
    db::transaction(async |tx|{
        lock_firm(tx,firm_id).await?;
        require_member(tx,firm_id,input.membership_id).await?;
        let vinculo=tx.query("SELECT vinculo FROM firm_user WHERE firm_id=$1 AND id=$2 AND active")
            .bind(firm_id).bind(input.member_id).scalar::<String>().await?.ok_or_else(||laravel::abort(404))?;
        if !["empregado","associado"].contains(&vinculo.as_str()){return Err(field_error("member_id","Rateio contratual aplica-se a empregado ou associado."));}
        let id=tx.query("INSERT INTO sucumbencia_split_agreements(firm_id,member_id,firm_bps,lawyer_bps,signed_reference_encrypted,valid_from,valid_until,created_by)
            VALUES($1,$2,$3,$4,$5,$6::date,$7::date,$8) RETURNING id").bind(firm_id).bind(input.member_id).bind(input.firm_bps).bind(input.lawyer_bps).bind(reference)
            .bind(input.valid_from).bind(input.valid_until).bind(input.membership_id).scalar::<i64>().await?.ok_or_else(||laravel::abort(500))?;
        audit_tx(tx,firm_id,input.actor_id,"finance.sucumbencia_split.created","SucumbenciaSplitAgreement",id,json!({"member_id":input.member_id})).await?;
        Ok(id)
    }).await
}

pub async fn update_member_vinculo(firm_id: i64, member_id: i64, vinculo: &str, actor_id: i64) -> laravel::Result<()> {
    if !["socio", "associado", "empregado", "autonomo"].contains(&vinculo) {
        return Err(field_error("vinculo", "Escolha um vínculo válido."));
    }
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        tx.query("SELECT id FROM firm_user WHERE firm_id=$1 AND id=$2 AND active FOR UPDATE")
            .bind(firm_id)
            .bind(member_id)
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
        tx.query("UPDATE firm_user SET vinculo=$1,updated_at=now() WHERE firm_id=$2 AND id=$3")
            .bind(vinculo)
            .bind(firm_id)
            .bind(member_id)
            .update()
            .await?;
        audit_tx(
            tx,
            firm_id,
            actor_id,
            "finance.member_vinculo.updated",
            "FirmUser",
            member_id,
            json!({"kind":vinculo}),
        )
        .await?;
        Ok(())
    })
    .await
}

#[allow(clippy::too_many_arguments)]
async fn distribute_sucumbencia(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    event_id: i64,
    case_id: i64,
    amount: i64,
    responsible: Option<i64>,
    paid_on: &str,
    membership_id: i64,
    actor_id: i64,
) -> laravel::Result<()> {
    let Some(member_id) = responsible else {
        record_distribution(
            tx,
            firm_id,
            event_id,
            DistributionDetails {
                member_id: None,
                owner: "holding",
                amount_cents: amount,
                category: "sucumbencia_pendente_rateio",
                finance_title_id: None,
            },
        )
        .await?;
        return Ok(());
    };
    let (vinculo, legal_form) = tx
        .query("SELECT fu.vinculo,f.legal_form FROM firm_user fu JOIN firms f ON f.id=fu.firm_id WHERE fu.firm_id=$1 AND fu.id=$2 AND fu.active FOR SHARE OF fu")
        .bind(firm_id)
        .bind(member_id)
        .select_one_as::<(String, String)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    match (vinculo.as_str(), legal_form.as_str()) {
        ("autonomo", "autonomo_pf") => {
            record_distribution(
                tx,
                firm_id,
                event_id,
                DistributionDetails {
                    member_id: Some(member_id),
                    owner: "lawyer",
                    amount_cents: amount,
                    category: "honorarios_sucumbencia",
                    finance_title_id: None,
                },
            )
            .await?
        }
        ("autonomo", _) => {
            record_distribution(
                tx,
                firm_id,
                event_id,
                DistributionDetails {
                    member_id: Some(member_id),
                    owner: "holding",
                    amount_cents: amount,
                    category: "sucumbencia_pendente_rateio",
                    finance_title_id: None,
                },
            )
            .await?
        }
        ("socio", _) => {
            record_distribution(
                tx,
                firm_id,
                event_id,
                DistributionDetails {
                    member_id: None,
                    owner: "firm",
                    amount_cents: amount,
                    category: "honorarios_sucumbencia",
                    finance_title_id: None,
                },
            )
            .await?
        }
        ("empregado" | "associado", _) => {
            let agreement=tx.query("SELECT firm_bps,lawyer_bps FROM sucumbencia_split_agreements WHERE firm_id=$1 AND member_id=$2 AND valid_from<=$3::date AND (valid_until IS NULL OR valid_until>=$3::date) ORDER BY valid_from DESC,id DESC LIMIT 1")
                .bind(firm_id).bind(member_id).bind(paid_on).select_one_as::<(i32,i32)>().await?;
            if let Some((firm_bps, _lawyer_bps)) = agreement {
                let firm_amount = ((i128::from(amount) * i128::from(firm_bps) + 5000) / 10000) as i64;
                let lawyer_amount = amount - firm_amount;
                record_distribution(
                    tx,
                    firm_id,
                    event_id,
                    DistributionDetails {
                        member_id: None,
                        owner: "firm",
                        amount_cents: firm_amount,
                        category: "honorarios_sucumbencia",
                        finance_title_id: None,
                    },
                )
                .await?;
                if lawyer_amount > 0 {
                    let payable_title_id = create_sucumbencia_payable_title(
                        tx,
                        firm_id,
                        case_id,
                        lawyer_amount,
                        paid_on,
                        membership_id,
                        actor_id,
                    )
                    .await?;
                    record_distribution(
                        tx,
                        firm_id,
                        event_id,
                        DistributionDetails {
                            member_id: Some(member_id),
                            owner: "lawyer",
                            amount_cents: lawyer_amount,
                            category: "sucumbencia_devida_advogado",
                            finance_title_id: Some(payable_title_id),
                        },
                    )
                    .await?;
                }
            } else {
                record_distribution(
                    tx,
                    firm_id,
                    event_id,
                    DistributionDetails {
                        member_id: Some(member_id),
                        owner: "holding",
                        amount_cents: amount,
                        category: "sucumbencia_pendente_rateio",
                        finance_title_id: None,
                    },
                )
                .await?;
            }
        }
        _ => return Err(laravel::abort(422)),
    }
    audit_tx(
        tx,
        firm_id,
        actor_id,
        "finance.sucumbencia.distributed",
        "CaseFeeEvent",
        event_id,
        json!({"kind":"sucumbencia"}),
    )
    .await?;
    let _ = membership_id;
    Ok(())
}

struct DistributionDetails<'a> {
    member_id: Option<i64>,
    owner: &'a str,
    amount_cents: i64,
    category: &'a str,
    finance_title_id: Option<i64>,
}

async fn record_distribution(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    event_id: i64,
    details: DistributionDetails<'_>,
) -> laravel::Result<()> {
    tx.query("INSERT INTO case_fee_distributions(firm_id,event_id,member_id,owner_kind,amount_cents,category_code,finance_title_id) VALUES($1,$2,$3,$4,$5,$6,$7)")
        .bind(firm_id).bind(event_id).bind(details.member_id).bind(details.owner).bind(details.amount_cents).bind(details.category).bind(details.finance_title_id).insert().await?;
    Ok(())
}

async fn create_sucumbencia_payable_title(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    case_id: i64,
    amount_cents: i64,
    due_on: &str,
    membership_id: i64,
    actor_id: i64,
) -> laravel::Result<i64> {
    let category_id = tx
        .query("SELECT id FROM finance_categories WHERE firm_id=$1 AND code='sucumbencia_devida_advogado' AND nature='passivo_terceiros' AND active")
        .bind(firm_id).scalar::<i64>().await?.ok_or_else(||laravel::abort(500))?;
    let competence = format!("{}-01", &due_on[..7]);
    let placeholder = format!(
        "Honorários advocatícios — Processo/Título nº 0 — Ref. {}/{}",
        &due_on[5..7],
        &due_on[..4]
    );
    let title_id = finance::create_title_in_transaction(
        tx,
        firm_id,
        NewTitle {
            kind: "pagar",
            category_id,
            default_account_id: None,
            contact_id: None,
            legal_case_id: Some(case_id),
            description: &placeholder,
            document_number: None,
            issued_on: due_on,
            due_on,
            competence_month: &competence,
            amount_cents,
            installments: 1,
            created_by: membership_id,
            audit_user_id: actor_id,
        },
    )
    .await?;
    let description = crypt::encrypt_string(&format!(
        "Honorários advocatícios — Processo/Título nº {title_id} — Ref. {}/{}",
        &due_on[5..7],
        &due_on[..4]
    ))?;
    tx.query("UPDATE finance_titles SET description=$1 WHERE firm_id=$2 AND id=$3")
        .bind(description)
        .bind(firm_id)
        .bind(title_id)
        .update()
        .await?;
    Ok(title_id)
}

#[allow(clippy::too_many_arguments)]
async fn record_transition(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    event_id: i64,
    from: Option<&str>,
    to: &str,
    date: &str,
    evidence: Option<&str>,
    membership_id: i64,
) -> laravel::Result<()> {
    let encrypted = evidence
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(crypt::encrypt_string)
        .transpose()?;
    tx.query("INSERT INTO case_fee_event_transitions(firm_id,event_id,from_stage,to_stage,transitioned_on,evidence_reference_encrypted,actor_membership_id)
        VALUES($1,$2,$3,$4,$5::date,$6,$7)").bind(firm_id).bind(event_id).bind(from).bind(to).bind(date).bind(encrypted).bind(membership_id).insert().await?;
    Ok(())
}

async fn require_member(tx: &mut AnyTransaction<'_>, firm_id: i64, membership_id: i64) -> laravel::Result<()> {
    tx.query("SELECT id FROM firm_user WHERE firm_id=$1 AND id=$2 AND active")
        .bind(firm_id)
        .bind(membership_id)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    Ok(())
}

async fn require_contact(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    contact_id: i64,
    kind: &str,
) -> laravel::Result<()> {
    let contact = tx
        .query("SELECT contact_type FROM contacts WHERE firm_id=$1 AND id=$2")
        .bind(firm_id)
        .bind(contact_id)
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if kind == "client" && contact != "client" {
        return Err(laravel::abort(404));
    }
    Ok(())
}

async fn lock_firm(tx: &mut AnyTransaction<'_>, firm_id: i64) -> laravel::Result<()> {
    tx.query("SELECT id FROM firms WHERE id=$1 FOR UPDATE")
        .bind(firm_id)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    Ok(())
}

async fn audit_tx(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    user_id: i64,
    action: &str,
    subject_type: &str,
    subject_id: i64,
    metadata: serde_json::Value,
) -> laravel::Result<()> {
    tx.query("INSERT INTO activity_log(firm_id,user_id,action,subject_type,subject_id,metadata,created_at) VALUES($1,$2,$3,$4,$5,$6,now())")
        .bind(firm_id).bind(user_id).bind(action).bind(subject_type).bind(subject_id).bind(metadata).insert().await?;
    Ok(())
}

fn agreement_from_row(row: StoredAgreement) -> laravel::Result<FeeAgreement> {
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

fn validate_agreement(input: &NewAgreement<'_>) -> laravel::Result<()> {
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
        || !valid_date(input.effective_on)
        || input.contract_reference_date.is_some_and(|date| !valid_date(date))
        || input.contract_filed_on.is_some_and(|date| !valid_date(date))
    {
        return Err(field_error(
            "fee_kind",
            "Revise o tipo, o valor e as referências do contrato.",
        ));
    }
    Ok(())
}

fn valid_date(value: &str) -> bool {
    value.parse::<laravel::time::civil::Date>().is_ok()
}

fn field_error(field: &str, message: &str) -> laravel::Error {
    let mut error = InvalidInput::new();
    error.add(field, message);
    error.into()
}
