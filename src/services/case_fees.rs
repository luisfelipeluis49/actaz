//! Fee agreements, recognition events, and sucumbência ownership for case fees (#42).
use laravel::crypt::{self, Encrypted};
use laravel::db::{self, AnyTransaction, FromRow};
use laravel::validation::InvalidInput;
use serde::Serialize;
use serde_json::json;

use super::finance::{self, NewTitle};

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

#[derive(Debug, Serialize)]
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
    pub titles: Vec<FeeEventTitle>,
}

#[derive(Debug, Serialize, FromRow)]
pub struct FeeEventTitle {
    pub id: i64,
    pub finance_title_id: i64,
    pub owner_kind: String,
    pub category_code: String,
    pub amount_cents: String,
    pub status: String,
    pub paid_cents: String,
    pub supersedes_id: Option<i64>,
    pub is_current: bool,
}

#[derive(FromRow)]
struct StoredFeeEvent {
    id: i64,
    legal_case_id: i64,
    case_reference: String,
    agreement_id: Option<i64>,
    event_kind: String,
    amount_cents: String,
    stage: String,
    recognition_on: String,
    client_contact_id: Option<i64>,
    opposing_contact_id: Option<i64>,
    responsible_membership_id: Option<i64>,
    receivable_title_id: Option<i64>,
    settlement_id: Option<i64>,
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
    pub ended_mandate: bool,
    pub issuance_already_recorded: bool,
    pub issuance_already_recorded_confirmed: bool,
}

#[derive(FromRow)]
struct StoredDestaqueRequest {
    id: i64,
    agreement_id: i64,
    event_id: i64,
    status: String,
    lifting_reference: Encrypted<String>,
    ended_mandate_confirmed: bool,
    ended_mandate: bool,
    issuance_already_recorded: bool,
    issuance_already_recorded_confirmed: bool,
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
    pub responsible_membership_id: Option<i64>,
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

pub async fn events(firm_id: i64, case_id: i64) -> laravel::Result<Vec<FeeEvent>> {
    let rows = db::query!(
        "SELECT e.id,e.legal_case_id,CASE WHEN lc.is_sealed THEN 'Processo restrito' ELSE COALESCE(lc.case_number,lc.title) END AS case_reference,
            e.agreement_id,e.event_kind,e.amount_cents::text AS amount_cents,e.stage,e.recognition_on::text AS recognition_on,
            e.client_contact_id,e.opposing_contact_id,e.responsible_membership_id,e.receivable_title_id,e.settlement_id
         FROM case_fee_events e JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
         WHERE e.firm_id={firm_id} AND e.legal_case_id={case_id} ORDER BY e.recognition_on,e.id"
    ).select_as::<StoredFeeEvent>().await?;
    attach_titles(firm_id, rows).await
}

async fn attach_titles(firm_id: i64, rows: Vec<StoredFeeEvent>) -> laravel::Result<Vec<FeeEvent>> {
    let mut events = Vec::with_capacity(rows.len());
    for row in rows {
        events.push(FeeEvent {
            id: row.id,
            legal_case_id: row.legal_case_id,
            case_reference: row.case_reference,
            agreement_id: row.agreement_id,
            event_kind: row.event_kind,
            amount_cents: row.amount_cents,
            stage: row.stage,
            recognition_on: row.recognition_on,
            client_contact_id: row.client_contact_id,
            opposing_contact_id: row.opposing_contact_id,
            responsible_membership_id: row.responsible_membership_id,
            receivable_title_id: row.receivable_title_id,
            settlement_id: row.settlement_id,
            titles: event_titles(firm_id, row.id).await?,
        });
    }
    Ok(events)
}

async fn event_titles(firm_id: i64, event_id: i64) -> laravel::Result<Vec<FeeEventTitle>> {
    db::query!("SELECT ft.id,ft.finance_title_id,ft.owner_kind,ft.category_code,ft.amount_cents::text AS amount_cents,
            t.status,COALESCE(sum(s.principal_cents) FILTER (WHERE s.reversed_by_entry_id IS NULL),0)::text AS paid_cents,
            ft.supersedes_id,(t.status<>'cancelado' AND NOT EXISTS(
                SELECT 1 FROM case_fee_event_titles child WHERE child.firm_id=ft.firm_id AND child.supersedes_id=ft.id
            )) AS is_current
        FROM case_fee_event_titles ft JOIN finance_titles t ON t.firm_id=ft.firm_id AND t.id=ft.finance_title_id
        LEFT JOIN finance_title_settlements s ON s.firm_id=t.firm_id AND s.title_id=t.id
        WHERE ft.firm_id={firm_id} AND ft.event_id={event_id}
        GROUP BY ft.id,t.id ORDER BY ft.id")
        .select_as::<FeeEventTitle>().await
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
        let (case_contact,case_responsible_user_id)=tx.query("SELECT contact_id,responsible_user_id FROM legal_cases WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id).bind(input.case_id).select_one_as::<(Option<i64>,Option<i64>)>().await?.ok_or_else(||laravel::abort(404))?;
        let client=case_contact.ok_or_else(||laravel::abort(422))?;
        let responsible_membership_id = if let Some(member_id)=input.responsible_membership_id {
            require_member(tx,firm_id,member_id).await?;
            member_id
        } else if let Some(user_id)=case_responsible_user_id {
            tx.query("SELECT id FROM firm_user WHERE firm_id=$1 AND user_id=$2 AND active")
                .bind(firm_id).bind(user_id).scalar::<i64>().await?.ok_or_else(||field_error("responsible_membership_id","Informe um advogado responsável ativo neste escritório."))?
        } else {
            return Err(field_error("responsible_membership_id","Informe o advogado responsável pela sucumbência recíproca."));
        };
        require_member(tx,firm_id,input.membership_id).await?;
        require_contact(tx,firm_id,client,"client").await?;
        require_contact(tx,firm_id,input.opposing_contact_id,"any").await?;
        let event=tx.query("INSERT INTO case_fee_events(firm_id,legal_case_id,event_kind,amount_cents,recognition_on,opposing_contact_id,responsible_membership_id,evidence_reference_encrypted,created_by)
            VALUES($1,$2,'sucumbencia',$3,$4::date,$5,$6,$7,$8) RETURNING id").bind(firm_id).bind(input.case_id).bind(input.amount_to_firm_cents)
            .bind(input.recorded_on).bind(input.opposing_contact_id).bind(responsible_membership_id).bind(evidence).bind(input.membership_id).scalar::<i64>().await?.ok_or_else(||laravel::abort(500))?;
        tx.query("INSERT INTO case_fee_reciprocal_obligations(firm_id,event_id,client_contact_id,amount_cents,recorded_on,evidence_reference_encrypted,created_by)
            VALUES($1,$2,$3,$4,$5::date,$6,$7)").bind(firm_id).bind(event).bind(client).bind(input.amount_from_client_cents).bind(input.recorded_on)
            .bind(input.evidence_reference.map(str::trim).filter(|v|!v.is_empty()).map(crypt::encrypt_string).transpose()?).bind(input.membership_id).insert().await?;
        record_transition(tx,firm_id,event,None,"previsao_condicional",input.recorded_on,input.evidence_reference,input.membership_id).await?;
        audit_tx(tx,firm_id,input.actor_id,"finance.case_fee_reciprocal.created","CaseFeeEvent",event,json!({"kind":"sucumbencia_reciproca"})).await?;
        Ok(event)
    }).await
}

pub async fn destaque_requests(firm_id: i64, case_id: i64) -> laravel::Result<Vec<DestaqueRequest>> {
    let rows = db::query!(
        "SELECT r.id,r.agreement_id,r.event_id,r.status,r.lifting_reference_encrypted AS lifting_reference,
        r.ended_mandate_confirmed,(lc.status IN ('closed','archived') OR COALESCE(c.contract_mandate_ended_on IS NOT NULL,false)) AS ended_mandate,
        COALESCE(e.stage IN ('a_receber','receita_realizada'),false) AS issuance_already_recorded,
        r.issuance_already_recorded_confirmed
        FROM case_fee_destaque_requests r
        JOIN legal_cases lc ON lc.firm_id=r.firm_id AND lc.id=r.legal_case_id
        LEFT JOIN contacts c ON c.firm_id=lc.firm_id AND c.id=lc.contact_id
        LEFT JOIN case_fee_events e ON e.firm_id=r.firm_id AND e.id=r.event_id
        WHERE r.firm_id={firm_id} AND r.legal_case_id={case_id} ORDER BY r.id DESC"
    )
    .select_as::<StoredDestaqueRequest>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| DestaqueRequest {
            id: row.id,
            agreement_id: row.agreement_id,
            event_id: row.event_id,
            status: row.status,
            lifting_reference: row.lifting_reference.as_str().to_owned(),
            ended_mandate_confirmed: row.ended_mandate_confirmed,
            ended_mandate: row.ended_mandate,
            issuance_already_recorded: row.issuance_already_recorded,
            issuance_already_recorded_confirmed: row.issuance_already_recorded_confirmed,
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
        let row=tx.query("SELECT r.legal_case_id,r.agreement_id,r.event_id,r.status,
            (lc.status IN ('closed','archived') OR COALESCE(c.contract_mandate_ended_on IS NOT NULL,false)),
            a.contract_reference_encrypted IS NOT NULL,a.contract_filed_on IS NOT NULL,COALESCE(e.stage,'')
            FROM case_fee_destaque_requests r JOIN legal_cases lc ON lc.firm_id=r.firm_id AND lc.id=r.legal_case_id
            LEFT JOIN contacts c ON c.firm_id=lc.firm_id AND c.id=lc.contact_id
            JOIN case_fee_agreements a ON a.firm_id=r.firm_id AND a.id=r.agreement_id
            LEFT JOIN case_fee_events e ON e.firm_id=r.firm_id AND e.id=r.event_id
            WHERE r.firm_id=$1 AND r.id=$2 FOR UPDATE OF r").bind(firm_id).bind(request_id)
            .select_one_as::<(i64,i64,i64,String,bool,bool,bool,String)>().await?.ok_or_else(||laravel::abort(404))?;
        if row.3!="rascunho"||!row.5||!row.6{return Err(field_error("stage","Para protocolar, o acordo precisa ter referência escrita assinada e data de juntada aos autos."));}
        let ended=row.4;
        if ended&&!confirm_ended_mandate{return Err(field_error("confirm_ended_mandate","O mandato ou o processo está encerrado. Confirme a necessidade de medida autônoma."));}
        let issued=row.7=="a_receber"||row.7=="receita_realizada";
        tx.query("UPDATE case_fee_destaque_requests SET status='pronto_para_protocolo',ended_mandate_confirmed=$1,updated_at=now() WHERE firm_id=$2 AND id=$3")
            .bind(ended&&confirm_ended_mandate).bind(firm_id).bind(request_id).update().await?;
        audit_tx(tx,firm_id,actor_id,"finance.case_fee_destaque.readied","CaseFeeDestaqueRequest",request_id,json!({"kind":"destaque"})).await?;
        Ok(DestaqueWarnings{ended_mandate:ended,issuance_already_recorded:issued})
    }).await
}

pub async fn protocolar_destaque_request(
    firm_id: i64,
    request_id: i64,
    confirm_ended_mandate: bool,
    confirm_issuance_already_recorded: bool,
    actor_id: i64,
) -> laravel::Result<DestaqueWarnings> {
    db::transaction(async |tx|{
        lock_firm(tx,firm_id).await?;
        let case_id=tx.query("SELECT legal_case_id FROM case_fee_destaque_requests WHERE firm_id=$1 AND id=$2")
            .bind(firm_id).bind(request_id).scalar::<i64>().await?.ok_or_else(||laravel::abort(404))?;
        tx.query("SELECT id FROM legal_cases WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id).bind(case_id).select_as::<(i64,)>().await?.first().ok_or_else(||laravel::abort(404))?;
        let row=tx.query("SELECT r.status,(lc.status IN ('closed','archived') OR COALESCE(c.contract_mandate_ended_on IS NOT NULL,false)),COALESCE(e.stage,'')
            FROM case_fee_destaque_requests r JOIN legal_cases lc ON lc.firm_id=r.firm_id AND lc.id=r.legal_case_id
            LEFT JOIN contacts c ON c.firm_id=lc.firm_id AND c.id=lc.contact_id
            LEFT JOIN case_fee_events e ON e.firm_id=r.firm_id AND e.id=r.event_id
            WHERE r.firm_id=$1 AND r.id=$2 FOR UPDATE OF r").bind(firm_id).bind(request_id)
            .select_one_as::<(String,bool,String)>().await?.ok_or_else(||laravel::abort(404))?;
        if row.0!="pronto_para_protocolo" {return Err(laravel::abort(404));}
        let warnings=DestaqueWarnings { ended_mandate:row.1, issuance_already_recorded:matches!(row.2.as_str(),"a_receber"|"receita_realizada") };
        if warnings.ended_mandate && !confirm_ended_mandate {
            return Err(field_error("confirm_ended_mandate","O mandato ou o processo está encerrado. Confirme a necessidade de medida autônoma."));
        }
        if warnings.issuance_already_recorded && !confirm_issuance_already_recorded {
            return Err(field_error("confirm_issuance_already_recorded","Há emissão registrada para este evento. Confirme que revisou a possibilidade de protocolo anterior à expedição."));
        }
        tx.query("UPDATE case_fee_destaque_requests SET status='protocolado',
                ended_mandate_confirmed=ended_mandate_confirmed OR $1,
                issuance_already_recorded_confirmed=issuance_already_recorded_confirmed OR $2,updated_at=now()
            WHERE firm_id=$3 AND id=$4")
            .bind(warnings.ended_mandate&&confirm_ended_mandate).bind(warnings.issuance_already_recorded&&confirm_issuance_already_recorded)
            .bind(firm_id).bind(request_id).update().await?;
        audit_tx(tx,firm_id,actor_id,"finance.case_fee_destaque.protocolado","CaseFeeDestaqueRequest",request_id,json!({"kind":"destaque"})).await?;
        Ok(warnings)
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
        if input.kind == "sucumbencia" && input.opposing_contact_id.is_none() {
            return Err(field_error("opposing_contact_id", "Vincule a parte devedora da sucumbência."));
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

/// Conditional recognition creates no title. A sucumbência split creates separate receivable titles.
#[allow(clippy::too_many_arguments)]
pub async fn transition_event(
    firm_id: i64,
    event_id: i64,
    to_stage: &str,
    transitioned_on: &str,
    evidence_reference: &str,
    cancel_reason: Option<&str>,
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
    if to_stage == "receita_realizada" {
        return Err(field_error(
            "stage",
            "Registre a baixa de cada título pelo Financeiro; o evento será realizado quando todos estiverem quitados.",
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
        lock_firm(tx, firm_id).await?;
        let case_id = tx.query("SELECT legal_case_id FROM case_fee_events WHERE firm_id=$1 AND id=$2")
            .bind(firm_id).bind(event_id).scalar::<i64>().await?.ok_or_else(|| laravel::abort(404))?;
        tx.query("SELECT id FROM legal_cases WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id).bind(case_id).select_as::<(i64,)>().await?.first().ok_or_else(|| laravel::abort(404))?;
        require_member(tx, firm_id, membership_id).await?;
        let row = tx.query("SELECT event_kind,amount_cents,stage,client_contact_id,opposing_contact_id,responsible_membership_id
            FROM case_fee_events WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id).bind(event_id)
            .select_one_as::<(String,i64,String,Option<i64>,Option<i64>,Option<i64>)>().await?.ok_or_else(|| laravel::abort(404))?;
        let (kind, amount, from, client, opposing, responsible) = row;
        if to_stage == "cancelado"
            && tx.query("SELECT EXISTS(SELECT 1 FROM case_fee_event_transitions WHERE firm_id=$1 AND event_id=$2 AND to_stage='receita_realizada')")
                .bind(firm_id).bind(event_id).scalar::<bool>().await?.unwrap_or(false)
        {
            return Err(field_error(
                "stage",
                "Um evento já realizado não pode ser cancelado; use o estorno do Financeiro para revisar as baixas.",
            ));
        }
        let primary_title = match (from.as_str(), to_stage) {
            ("previsao_condicional", "a_receber") => {
                let specs = title_specs(tx, firm_id, &kind, amount, responsible, transitioned_on).await?;
                let mut first = None;
                for spec in specs {
                    let id = create_event_receivable_title(tx, firm_id, event_id, case_id, spec,
                        if kind == "sucumbencia" { opposing } else { client }, transitioned_on,
                        membership_id, actor_id, None).await?;
                    if first.is_none() || spec.owner == "firm" { first = Some(id); }
                }
                let primary = first.ok_or_else(|| laravel::abort(500))?;
                tx.query("UPDATE case_fee_events SET stage='a_receber',receivable_title_id=$1,settlement_id=NULL,updated_at=now() WHERE firm_id=$2 AND id=$3")
                    .bind(primary).bind(firm_id).bind(event_id).update().await?;
                Some(primary)
            }
            ("previsao_condicional", "cancelado") | ("a_receber", "cancelado") => {
                if from == "a_receber" {
                    let titles = current_event_title_ids(tx, firm_id, event_id).await?;
                    if titles.is_empty() { return Err(laravel::abort(422)); }
                    tx.query("SELECT set_config('actaz.case_fee_title_cancel','on',true)")
                        .statement().await?;
                    for title_id in titles {
                        let generic_reason=format!("Cancelado via evento de honorários #{event_id}");
                        finance::cancel_title_in_transaction(tx, firm_id, title_id, &generic_reason, actor_id).await?;
                    }
                    tx.query("SELECT set_config('actaz.case_fee_title_cancel','off',true)")
                        .statement().await?;
                }
                tx.query("UPDATE case_fee_events SET stage='cancelado',cancel_reason_encrypted=$1,updated_at=now() WHERE firm_id=$2 AND id=$3")
                    .bind(cancellation).bind(firm_id).bind(event_id).update().await?;
                None
            }
            _ => return Err(field_error("stage", "Essa transição não é permitida.")),
        };
        record_transition(tx, firm_id, event_id, Some(&from), to_stage, transitioned_on, Some(evidence_reference), membership_id).await?;
        audit_tx(tx, firm_id, actor_id, "finance.case_fee_event.transitioned", "CaseFeeEvent", event_id,
            json!({"kind":kind,"from":from,"to":to_stage})).await?;
        Ok(primary_title)
    }).await
}

#[derive(Clone, Copy)]
struct EventTitleSpec {
    owner: &'static str,
    member_id: Option<i64>,
    category: &'static str,
    amount_cents: i64,
}

async fn title_specs(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    kind: &str,
    amount_cents: i64,
    responsible: Option<i64>,
    as_of: &str,
) -> laravel::Result<Vec<EventTitleSpec>> {
    if kind != "sucumbencia" {
        let category = match kind {
            "contratual" => "honorarios_contratuais",
            "exito" => "honorarios_exito",
            _ => return Err(laravel::abort(422)),
        };
        return Ok(vec![EventTitleSpec {
            owner: "firm",
            member_id: None,
            category,
            amount_cents,
        }]);
    }
    let Some(member_id) = responsible else {
        return Ok(vec![EventTitleSpec {
            owner: "holding",
            member_id: None,
            category: "sucumbencia_pendente_rateio",
            amount_cents,
        }]);
    };
    let vinculo = tx
        .query("SELECT vinculo FROM firm_user WHERE firm_id=$1 AND id=$2 AND active FOR SHARE")
        .bind(firm_id)
        .bind(member_id)
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    match vinculo.as_str() {
        "autonomo" => Ok(vec![EventTitleSpec {
            owner: "lawyer",
            member_id: Some(member_id),
            category: "sucumbencia_devida_advogado",
            amount_cents,
        }]),
        "socio" => Ok(vec![EventTitleSpec {
            owner: "firm",
            member_id: None,
            category: "honorarios_sucumbencia",
            amount_cents,
        }]),
        "empregado" | "associado" => {
            let agreement = tx.query("SELECT lawyer_bps FROM sucumbencia_split_agreements WHERE firm_id=$1 AND member_id=$2 AND valid_from<=$3::date AND (valid_until IS NULL OR valid_until>=$3::date) ORDER BY valid_from DESC,id DESC LIMIT 1")
                .bind(firm_id).bind(member_id).bind(as_of).scalar::<i32>().await?;
            let Some(lawyer_bps) = agreement else {
                return Ok(vec![EventTitleSpec {
                    owner: "holding",
                    member_id: Some(member_id),
                    category: "sucumbencia_pendente_rateio",
                    amount_cents,
                }]);
            };
            let lawyer_amount = ((i128::from(amount_cents) * i128::from(lawyer_bps)) / 10000) as i64;
            let firm_amount = amount_cents - lawyer_amount;
            if lawyer_amount <= 0 || firm_amount <= 0 {
                return Err(field_error(
                    "amount_brl",
                    "O valor é insuficiente para criar os dois títulos do rateio.",
                ));
            }
            Ok(vec![
                EventTitleSpec {
                    owner: "firm",
                    member_id: None,
                    category: "honorarios_sucumbencia",
                    amount_cents: firm_amount,
                },
                EventTitleSpec {
                    owner: "lawyer",
                    member_id: Some(member_id),
                    category: "sucumbencia_devida_advogado",
                    amount_cents: lawyer_amount,
                },
            ])
        }
        _ => Err(laravel::abort(422)),
    }
}

#[allow(clippy::too_many_arguments)]
async fn create_event_receivable_title(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    event_id: i64,
    case_id: i64,
    spec: EventTitleSpec,
    contact_id: Option<i64>,
    due_on: &str,
    membership_id: i64,
    actor_id: i64,
    supersedes_id: Option<i64>,
) -> laravel::Result<i64> {
    let nature = if matches!(
        spec.category,
        "sucumbencia_devida_advogado" | "sucumbencia_pendente_rateio"
    ) {
        "passivo_terceiros"
    } else {
        "receita"
    };
    let category_id = tx
        .query("SELECT id FROM finance_categories WHERE firm_id=$1 AND code=$2 AND active AND nature=$3")
        .bind(firm_id)
        .bind(spec.category)
        .bind(nature)
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(422))?;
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
            kind: "receber",
            category_id,
            default_account_id: None,
            contact_id,
            legal_case_id: Some(case_id),
            description: &placeholder,
            document_number: None,
            issued_on: due_on,
            due_on,
            competence_month: &competence,
            amount_cents: spec.amount_cents,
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
    tx.query("INSERT INTO case_fee_event_titles(firm_id,event_id,finance_title_id,owner_kind,member_id,category_code,amount_cents,supersedes_id) VALUES($1,$2,$3,$4,$5,$6,$7,$8)")
        .bind(firm_id).bind(event_id).bind(title_id).bind(spec.owner).bind(spec.member_id).bind(spec.category).bind(spec.amount_cents).bind(supersedes_id).insert().await?;
    Ok(title_id)
}

async fn current_event_title_ids(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    event_id: i64,
) -> laravel::Result<Vec<i64>> {
    let rows = tx.query("SELECT ft.finance_title_id FROM case_fee_event_titles ft JOIN finance_titles t ON t.firm_id=ft.firm_id AND t.id=ft.finance_title_id
        WHERE ft.firm_id=$1 AND ft.event_id=$2 AND t.status<>'cancelado'
        AND NOT EXISTS(SELECT 1 FROM case_fee_event_titles child WHERE child.firm_id=ft.firm_id AND child.supersedes_id=ft.id)
        ORDER BY ft.id FOR UPDATE OF ft,t")
        .bind(firm_id).bind(event_id).select_as::<(i64,)>().await?;
    Ok(rows.into_iter().map(|row| row.0).collect())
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
    db::query!("SELECT e.id AS event_id,e.legal_case_id,CASE WHEN lc.is_sealed THEN 'Processo restrito' ELSE COALESCE(lc.case_number,lc.title) END AS case_reference,
        e.event_kind,e.stage,ft.owner_kind,ft.category_code,payout.finance_title_id,ft.amount_cents::text AS amount_cents,u.name AS member_name
        FROM case_fee_event_titles ft
        JOIN case_fee_events e ON e.firm_id=ft.firm_id AND e.id=ft.event_id
        JOIN finance_titles t ON t.firm_id=ft.firm_id AND t.id=ft.finance_title_id
        JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
        LEFT JOIN firm_user fu ON fu.firm_id=ft.firm_id AND fu.id=ft.member_id LEFT JOIN users u ON u.id=fu.user_id
        LEFT JOIN LATERAL (SELECT d.finance_title_id FROM case_fee_distributions d JOIN finance_titles pt ON pt.firm_id=d.firm_id AND pt.id=d.finance_title_id
            WHERE d.firm_id=ft.firm_id AND d.event_id=ft.event_id AND d.owner_kind='lawyer' AND pt.status<>'cancelado' ORDER BY d.id DESC LIMIT 1) payout ON ft.owner_kind='lawyer'
        WHERE ft.firm_id={firm_id} AND e.event_kind='sucumbencia' AND t.status<>'cancelado'
          AND NOT EXISTS(SELECT 1 FROM case_fee_event_titles child WHERE child.firm_id=ft.firm_id AND child.supersedes_id=ft.id)
          AND lc.id IN (
            SELECT visible.id FROM legal_cases visible WHERE visible.firm_id={firm_id}
            AND EXISTS(SELECT 1 FROM firm_user fu JOIN profile_permission pp ON pp.profile_id=fu.profile_id JOIN permissions p ON p.id=pp.permission_id
                WHERE fu.firm_id=visible.firm_id AND fu.user_id={user_id} AND fu.active AND p.key='law.cases.view')
            AND (NOT visible.is_sealed OR EXISTS(SELECT 1 FROM case_members cm WHERE cm.firm_id=visible.firm_id AND cm.legal_case_id=visible.id AND cm.user_id={user_id})
                 OR EXISTS(SELECT 1 FROM firm_user fu JOIN profile_permission pp ON pp.profile_id=fu.profile_id JOIN permissions p ON p.id=pp.permission_id
                    WHERE fu.firm_id=visible.firm_id AND fu.user_id={user_id} AND fu.active AND p.key='law.cases.all.view')
                 OR (NOT visible.strict_seal AND EXISTS(SELECT 1 FROM firm_user fu JOIN profile_permission pp ON pp.profile_id=fu.profile_id JOIN permissions p ON p.id=pp.permission_id
                    WHERE fu.firm_id=visible.firm_id AND fu.user_id={user_id} AND fu.active AND p.key='law.cases.sealed.manage')))
        ) ORDER BY e.recognition_on DESC,e.id DESC,ft.id")
        .select_as::<DistributionSummary>().await
}

/// All fee recognition events visible to a finance user, including conditional forecasts without titles.
pub async fn firm_events(firm_id: i64, user_id: i64) -> laravel::Result<Vec<FeeEvent>> {
    let rows = db::query!(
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
    .select_as::<StoredFeeEvent>()
    .await?;
    attach_titles(firm_id, rows).await
}

pub async fn create_split_agreement(firm_id: i64, input: NewSplitAgreement<'_>) -> laravel::Result<i64> {
    if !(1..=9999).contains(&input.firm_bps)
        || !(1..=9999).contains(&input.lawyer_bps)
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
    if input
        .valid_until
        .is_some_and(|valid_until| valid_until < input.valid_from)
    {
        return Err(field_error(
            "valid_until",
            "A data final deve ser igual ou posterior à data inicial.",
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
        reissue_unpaid_holding_events(tx,firm_id,input.member_id,input.membership_id,input.actor_id).await?;
        audit_tx(tx,firm_id,input.actor_id,"finance.sucumbencia_split.created","SucumbenciaSplitAgreement",id,json!({"member_id":input.member_id})).await?;
        Ok(id)
    }).await
}

/// Paid holding balances cannot be safely reclassified with the current #47 entry/undo model.
/// Keep them in the liability category until a dedicated append-only movement is available.
pub async fn reclassify_paid_pending_event(firm_id: i64, event_id: i64) -> laravel::Result<()> {
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        let case_id = tx.query("SELECT legal_case_id FROM case_fee_events WHERE firm_id=$1 AND id=$2")
            .bind(firm_id).bind(event_id).scalar::<i64>().await?.ok_or_else(||laravel::abort(404))?;
        tx.query("SELECT id FROM legal_cases WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id).bind(case_id).select_as::<(i64,)>().await?.first().ok_or_else(||laravel::abort(404))?;
        let event = tx.query("SELECT event_kind,stage,responsible_membership_id FROM case_fee_events WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id).bind(event_id).select_one_as::<(String,String,Option<i64>)>().await?.ok_or_else(||laravel::abort(404))?;
        if event.0 != "sucumbencia" || event.1 != "receita_realizada" || event.2.is_none() {
            return Err(field_error("event_id", "O evento não possui sucumbência pendente quitada para reclassificar."));
        }
        let member_id = event.2.ok_or_else(||laravel::abort(422))?;
        let paid_holding = tx.query("SELECT EXISTS(SELECT 1 FROM case_fee_event_titles ft JOIN finance_titles t ON t.firm_id=ft.firm_id AND t.id=ft.finance_title_id
            WHERE ft.firm_id=$1 AND ft.event_id=$2 AND ft.owner_kind='holding' AND t.status='quitado'
              AND NOT EXISTS(SELECT 1 FROM case_fee_event_titles child WHERE child.firm_id=ft.firm_id AND child.supersedes_id=ft.id))")
            .bind(firm_id).bind(event_id).scalar::<bool>().await?.unwrap_or(false);
        if !paid_holding {
            return Err(field_error("event_id", "A sucumbência pendente ainda não foi quitada."));
        }
        let recognition_date = tx.query("SELECT transitioned_on::text FROM case_fee_event_transitions
            WHERE firm_id=$1 AND event_id=$2 AND to_stage='a_receber' ORDER BY id DESC LIMIT 1")
            .bind(firm_id).bind(event_id).scalar::<String>().await?.ok_or_else(||laravel::abort(422))?;
        let has_applicable_agreement = tx.query("SELECT EXISTS(SELECT 1 FROM sucumbencia_split_agreements
            WHERE firm_id=$1 AND member_id=$2 AND valid_from<=$3::date AND (valid_until IS NULL OR valid_until>=$3::date))")
            .bind(firm_id).bind(member_id).bind(&recognition_date)
            .scalar::<bool>().await?.unwrap_or(false);
        if !has_applicable_agreement {
            return Err(field_error("event_id", "Registre um acordo de rateio vigente na data da expedição antes de reclassificar."));
        }
        Err(field_error("event_id", "A reclassificação foi bloqueada: o Financeiro ainda não oferece movimento contábil append-only com estorno integrado. O valor permanece em Sucumbência pendente de rateio."))
    }).await
}

async fn reissue_unpaid_holding_events(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    member_id: i64,
    membership_id: i64,
    actor_id: i64,
) -> laravel::Result<()> {
    let candidates = tx.query("SELECT e.id,e.legal_case_id,e.amount_cents,e.opposing_contact_id,stage.transitioned_on::text,ft.id,ft.finance_title_id
        FROM case_fee_events e
        JOIN LATERAL (SELECT transitioned_on FROM case_fee_event_transitions tr WHERE tr.firm_id=e.firm_id AND tr.event_id=e.id AND tr.to_stage='a_receber' ORDER BY tr.id DESC LIMIT 1) stage ON true
        JOIN case_fee_event_titles ft ON ft.firm_id=e.firm_id AND ft.event_id=e.id AND ft.owner_kind='holding' AND ft.category_code='sucumbencia_pendente_rateio'
        JOIN finance_titles t ON t.firm_id=ft.firm_id AND t.id=ft.finance_title_id
        WHERE e.firm_id=$1 AND e.event_kind='sucumbencia' AND e.stage='a_receber' AND e.responsible_membership_id=$2
          AND t.status='aberto'
          AND NOT EXISTS(SELECT 1 FROM case_fee_event_titles child WHERE child.firm_id=ft.firm_id AND child.supersedes_id=ft.id)
          AND NOT EXISTS(SELECT 1 FROM finance_title_settlements s WHERE s.firm_id=t.firm_id AND s.title_id=t.id)
        ORDER BY e.legal_case_id,e.id")
        .bind(firm_id).bind(member_id)
        .select_as::<(i64,i64,i64,Option<i64>,String,i64,i64)>().await?;
    let mut case_ids = candidates.iter().map(|row| row.1).collect::<Vec<_>>();
    case_ids.sort_unstable();
    case_ids.dedup();
    for case_id in case_ids {
        tx.query("SELECT id FROM legal_cases WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id)
            .bind(case_id)
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
    }
    for (event_id, case_id, amount, opposing, as_of, relation_id, old_title_id) in candidates {
        let row = tx
            .query(
                "SELECT e.event_kind,e.amount_cents,e.stage,e.opposing_contact_id,e.responsible_membership_id
            FROM case_fee_events e WHERE e.firm_id=$1 AND e.id=$2 FOR UPDATE",
            )
            .bind(firm_id)
            .bind(event_id)
            .select_one_as::<(String, i64, String, Option<i64>, Option<i64>)>()
            .await?;
        let Some((kind, current_amount, stage, current_opposing, responsible)) = row else {
            continue;
        };
        if kind != "sucumbencia"
            || stage != "a_receber"
            || current_amount != amount
            || responsible != Some(member_id)
            || current_opposing != opposing
        {
            continue;
        }
        let old_status = tx
            .query(
                "SELECT t.status,ft.owner_kind,ft.category_code FROM case_fee_event_titles ft
            JOIN finance_titles t ON t.firm_id=ft.firm_id AND t.id=ft.finance_title_id
            WHERE ft.firm_id=$1 AND ft.event_id=$2 AND ft.id=$3 AND ft.finance_title_id=$4 FOR UPDATE OF ft,t",
            )
            .bind(firm_id)
            .bind(event_id)
            .bind(relation_id)
            .bind(old_title_id)
            .select_one_as::<(String, String, String)>()
            .await?;
        if old_status
            .as_ref()
            .is_none_or(|row| row.0 != "aberto" || row.1 != "holding" || row.2 != "sucumbencia_pendente_rateio")
        {
            continue;
        }
        let specs = title_specs(tx, firm_id, "sucumbencia", amount, Some(member_id), &as_of).await?;
        if specs.len() != 2 {
            continue;
        }
        tx.query("SELECT set_config('actaz.case_fee_title_cancel','on',true)")
            .statement()
            .await?;
        finance::cancel_title_in_transaction(tx, firm_id, old_title_id, "Reemissão após acordo de rateio", actor_id)
            .await?;
        tx.query("SELECT set_config('actaz.case_fee_title_cancel','off',true)")
            .statement()
            .await?;
        let mut primary = None;
        for spec in specs {
            let title_id = create_event_receivable_title(
                tx,
                firm_id,
                event_id,
                case_id,
                spec,
                opposing,
                &as_of,
                membership_id,
                actor_id,
                Some(relation_id),
            )
            .await?;
            if primary.is_none() || spec.owner == "firm" {
                primary = Some(title_id);
            }
        }
        let primary = primary.ok_or_else(|| laravel::abort(500))?;
        tx.query("UPDATE case_fee_events SET receivable_title_id=$1,updated_at=now() WHERE firm_id=$2 AND id=$3")
            .bind(primary)
            .bind(firm_id)
            .bind(event_id)
            .update()
            .await?;
        record_transition(
            tx,
            firm_id,
            event_id,
            Some("a_receber"),
            "a_receber",
            &as_of,
            Some("Títulos reemitidos após acordo de rateio"),
            membership_id,
        )
        .await?;
        audit_tx(
            tx,
            firm_id,
            actor_id,
            "finance.case_fee_event.titles_reissued",
            "CaseFeeEvent",
            event_id,
            json!({"kind":"sucumbencia","reason":"split_agreement_reissue"}),
        )
        .await?;
    }
    Ok(())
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

pub(crate) async fn sync_event_after_title_settlement_tx(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    title_id: i64,
    paid_on: &str,
    membership_id: i64,
    actor_id: i64,
) -> laravel::Result<()> {
    let Some((event_id, stage, kind, case_id)) = tx
        .query(
            "SELECT e.id,e.stage,e.event_kind,e.legal_case_id
        FROM case_fee_event_titles ft JOIN case_fee_events e ON e.firm_id=ft.firm_id AND e.id=ft.event_id
        WHERE ft.firm_id=$1 AND ft.finance_title_id=$2 FOR UPDATE OF e",
        )
        .bind(firm_id)
        .bind(title_id)
        .select_one_as::<(i64, String, String, i64)>()
        .await?
    else {
        return Ok(());
    };
    if stage != "a_receber" {
        return Ok(());
    }
    let counts = tx.query("SELECT count(*)::bigint,count(*) FILTER (WHERE t.status<>'quitado')::bigint
        FROM case_fee_event_titles ft JOIN finance_titles t ON t.firm_id=ft.firm_id AND t.id=ft.finance_title_id
        WHERE ft.firm_id=$1 AND ft.event_id=$2
          AND NOT EXISTS(SELECT 1 FROM case_fee_event_titles child WHERE child.firm_id=ft.firm_id AND child.supersedes_id=ft.id)")
        .bind(firm_id).bind(event_id).select_one_as::<(i64,i64)>().await?.ok_or_else(||laravel::abort(500))?;
    if counts.0 == 0 || counts.1 != 0 {
        return Ok(());
    }
    let settlement_id = tx
        .query(
            "SELECT s.id FROM case_fee_event_titles ft JOIN finance_title_settlements s
        ON s.firm_id=ft.firm_id AND s.title_id=ft.finance_title_id AND s.reversed_by_entry_id IS NULL
        WHERE ft.firm_id=$1 AND ft.event_id=$2 ORDER BY s.id DESC LIMIT 1",
        )
        .bind(firm_id)
        .bind(event_id)
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(500))?;
    tx.query("SELECT set_config('actaz.case_fee_lifecycle_sync','on',true)")
        .statement()
        .await?;
    tx.query("UPDATE case_fee_events SET stage='receita_realizada',settlement_id=$1,updated_at=now() WHERE firm_id=$2 AND id=$3")
        .bind(settlement_id).bind(firm_id).bind(event_id).update().await?;
    tx.query("SELECT set_config('actaz.case_fee_lifecycle_sync','off',true)")
        .statement()
        .await?;
    record_transition(
        tx,
        firm_id,
        event_id,
        Some("a_receber"),
        "receita_realizada",
        paid_on,
        Some("Todos os títulos do evento foram quitados"),
        membership_id,
    )
    .await?;
    audit_tx(
        tx,
        firm_id,
        actor_id,
        "finance.case_fee_event.realized",
        "CaseFeeEvent",
        event_id,
        json!({"kind":kind,"to":"receita_realizada"}),
    )
    .await?;
    if kind == "sucumbencia" {
        distribute_realized_sucumbencia(tx, firm_id, event_id, case_id, paid_on, membership_id, actor_id).await?;
    }
    Ok(())
}

pub(crate) async fn sync_event_after_title_reversal_tx(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    title_id: i64,
    reversed_on: &str,
    membership_id: i64,
    actor_id: i64,
) -> laravel::Result<()> {
    let Some((event_id, stage, kind, owner)) = tx
        .query(
            "SELECT e.id,e.stage,e.event_kind,ft.owner_kind
        FROM case_fee_event_titles ft JOIN case_fee_events e ON e.firm_id=ft.firm_id AND e.id=ft.event_id
        WHERE ft.firm_id=$1 AND ft.finance_title_id=$2 FOR UPDATE OF e",
        )
        .bind(firm_id)
        .bind(title_id)
        .select_one_as::<(i64, String, String, String)>()
        .await?
    else {
        return Ok(());
    };
    if owner == "lawyer"
        && tx
            .query("SELECT EXISTS(SELECT 1 FROM finance_titles WHERE firm_id=$1 AND id=$2 AND status<>'quitado')")
            .bind(firm_id)
            .bind(title_id)
            .scalar::<bool>()
            .await?
            .unwrap_or(false)
        && let Some(payable_id) = tx
            .query(
                "SELECT d.finance_title_id FROM case_fee_distributions d
                JOIN finance_titles t ON t.firm_id=d.firm_id AND t.id=d.finance_title_id
                WHERE d.firm_id=$1 AND d.event_id=$2 AND d.owner_kind='lawyer' AND t.status<>'cancelado'
                ORDER BY d.id DESC LIMIT 1",
            )
            .bind(firm_id)
            .bind(event_id)
            .scalar::<i64>()
            .await?
    {
        let payout_settled = tx
            .query("SELECT EXISTS(SELECT 1 FROM finance_title_settlements WHERE firm_id=$1 AND title_id=$2 AND reversed_by_entry_id IS NULL)")
            .bind(firm_id)
            .bind(payable_id)
            .scalar::<bool>()
            .await?
            .unwrap_or(false);
        if payout_settled {
            return Err(field_error(
                "settlement_id",
                "Estorne primeiro o pagamento ao advogado antes de estornar o recebimento da sucumbência.",
            ));
        }
        finance::cancel_title_in_transaction(
            tx,
            firm_id,
            payable_id,
            "Estorno de recebimento de sucumbência",
            actor_id,
        )
        .await?;
    }
    if stage != "receita_realizada" {
        return Ok(());
    }
    let unsettled = tx.query("SELECT EXISTS(SELECT 1 FROM case_fee_event_titles ft JOIN finance_titles t ON t.firm_id=ft.firm_id AND t.id=ft.finance_title_id
        WHERE ft.firm_id=$1 AND ft.event_id=$2 AND t.status<>'quitado'
          AND NOT EXISTS(SELECT 1 FROM case_fee_event_titles child WHERE child.firm_id=ft.firm_id AND child.supersedes_id=ft.id))")
        .bind(firm_id).bind(event_id).scalar::<bool>().await?.unwrap_or(false);
    if !unsettled {
        return Ok(());
    }
    tx.query("SELECT set_config('actaz.case_fee_lifecycle_sync','on',true)")
        .statement()
        .await?;
    tx.query(
        "UPDATE case_fee_events SET stage='a_receber',settlement_id=NULL,updated_at=now() WHERE firm_id=$1 AND id=$2",
    )
    .bind(firm_id)
    .bind(event_id)
    .update()
    .await?;
    tx.query("SELECT set_config('actaz.case_fee_lifecycle_sync','off',true)")
        .statement()
        .await?;
    record_transition(
        tx,
        firm_id,
        event_id,
        Some("receita_realizada"),
        "a_receber",
        reversed_on,
        Some("Estorno de baixa; evento parcialmente recebido"),
        membership_id,
    )
    .await?;
    audit_tx(
        tx,
        firm_id,
        actor_id,
        "finance.case_fee_event.reopened",
        "CaseFeeEvent",
        event_id,
        json!({"kind":kind,"from":"receita_realizada","to":"a_receber"}),
    )
    .await?;
    Ok(())
}

async fn distribute_realized_sucumbencia(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    event_id: i64,
    case_id: i64,
    paid_on: &str,
    membership_id: i64,
    actor_id: i64,
) -> laravel::Result<()> {
    let rows = tx.query("SELECT ft.owner_kind,ft.member_id,ft.category_code,ft.amount_cents
        FROM case_fee_event_titles ft JOIN finance_titles t ON t.firm_id=ft.firm_id AND t.id=ft.finance_title_id
        WHERE ft.firm_id=$1 AND ft.event_id=$2 AND t.status<>'cancelado'
          AND NOT EXISTS(SELECT 1 FROM case_fee_event_titles child WHERE child.firm_id=ft.firm_id AND child.supersedes_id=ft.id)
        ORDER BY ft.id")
        .bind(firm_id).bind(event_id).select_as::<(String,Option<i64>,String,i64)>().await?;
    for (owner, member_id, category, amount) in rows {
        let (payable, record_lawyer_distribution) = if owner == "lawyer" {
            let existing = tx.query("SELECT d.finance_title_id FROM case_fee_distributions d JOIN finance_titles pt ON pt.firm_id=d.firm_id AND pt.id=d.finance_title_id
                WHERE d.firm_id=$1 AND d.event_id=$2 AND d.owner_kind='lawyer' AND pt.status<>'cancelado'
                ORDER BY d.id DESC LIMIT 1")
                .bind(firm_id).bind(event_id).scalar::<i64>().await?;
            if let Some(title_id) = existing {
                (Some(title_id), false)
            } else {
                (
                    Some(
                        create_sucumbencia_payable_title(
                            tx,
                            firm_id,
                            case_id,
                            amount,
                            paid_on,
                            membership_id,
                            actor_id,
                        )
                        .await?,
                    ),
                    true,
                )
            }
        } else {
            (None, true)
        };
        if record_lawyer_distribution {
            record_distribution(
                tx,
                firm_id,
                event_id,
                DistributionDetails {
                    member_id,
                    owner: &owner,
                    amount_cents: amount,
                    category: &category,
                    finance_title_id: payable,
                },
            )
            .await?;
        }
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

fn validate_agreement_fields(input: &NewAgreement<'_>) -> laravel::Result<()> {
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

fn validate_agreement_dates(input: &NewAgreement<'_>) -> laravel::Result<()> {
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

fn valid_date(value: &str) -> bool {
    value.parse::<laravel::time::civil::Date>().is_ok()
}

fn field_error(field: &str, message: &str) -> laravel::Error {
    let mut error = InvalidInput::new();
    error.add(field, message);
    error.into()
}
