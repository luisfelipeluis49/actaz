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
    pub signed_reference: Encrypted<String>,
    pub valid_from: String,
    pub valid_until: Option<String>,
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
    if !["contratual", "exito", "sucumbencia"].contains(&input.kind) || input.amount_cents <= 0 {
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
            tx.query("SELECT id FROM case_fee_agreements WHERE firm_id=$1 AND legal_case_id=$2 AND id=$3")
                .bind(firm_id).bind(input.case_id).bind(id).select_as::<(i64,)>().await?.first().ok_or_else(||laravel::abort(404))?;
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
            .bind(if input.kind=="sucumbencia" {input.opposing_contact_id} else {input.client_contact_id.or(case_contact)})
            .bind(input.opposing_contact_id).bind(input.responsible_membership_id).bind(evidence).bind(input.membership_id)
            .scalar::<i64>().await?.ok_or_else(||laravel::abort(500))?;
        record_transition(tx,firm_id,id,None,"previsao_condicional",input.recognition_on,evidence.as_ref().map(|_| input.evidence_reference).flatten(),input.membership_id).await?;
        audit_tx(tx,firm_id,input.actor_id,"finance.case_fee_event.created","CaseFeeEvent",id,json!({"kind":input.kind,"stage":"previsao_condicional"})).await?;
        Ok(id)
    }).await
}

/// Advance a recognition event. The conditional stage never creates a title; `a_receber` creates exactly one.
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
    if !["a_receber", "receita_realizada", "cancelado"].contains(&to_stage) || evidence_reference.chars().count() > 120
    {
        return Err(field_error(
            "stage",
            "Informe uma etapa válida e uma referência com até 120 caracteres.",
        ));
    }
    if to_stage == "cancelado"
        && cancel_reason.map_or(true, |reason| reason.trim().is_empty() || reason.chars().count() > 160)
    {
        return Err(field_error(
            "cancel_reason",
            "Informe o motivo do cancelamento (até 160 caracteres).",
        ));
    }
    let evidence = if evidence_reference.trim().is_empty() {
        None
    } else {
        Some(crypt::encrypt_string(evidence_reference.trim())?)
    };
    let cancellation = cancel_reason.map(str::trim).map(crypt::encrypt_string).transpose()?;
    db::transaction(async |tx| {
        lock_firm(tx,firm_id).await?;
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
                let (account_id,paid_on)=tx.query("SELECT default_account_id, due_on::text FROM finance_titles WHERE firm_id=$1 AND id=$2")
                    .bind(firm_id).bind(title).select_one_as::<(Option<i64>,String)>().await?.ok_or_else(||laravel::abort(404))?;
                let account_id=account_id.ok_or_else(||field_error("account_id","Selecione uma conta para registrar o recebimento."))?;
                let _=paid_on;
                let entry_id=finance::settle_title_tx(tx,firm_id,title,NewSettlement{account_id,principal_cents:amount,acrescimo_cents:0,desconto_cents:0,paid_on:transitioned_on,created_by:membership_id,audit_user_id:actor_id}).await?;
                let settlement=tx.query("SELECT id FROM finance_title_settlements WHERE firm_id=$1 AND entry_id=$2")
                    .bind(firm_id).bind(entry_id).scalar::<i64>().await?.ok_or_else(||laravel::abort(500))?;
                Some(settlement)
            }
            ("previsao_condicional","cancelado")|("a_receber","cancelado") => None,
            _=>return Err(field_error("stage","Essa transição não é permitida.")),
        };
        if to_stage=="receita_realizada" { distribute_sucumbencia(tx,firm_id,event_id,amount,responsible,transitioned_on,membership_id,actor_id).await?; }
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
    db::query!("SELECT s.id,s.member_id,u.name AS member_name,fu.vinculo,s.firm_bps,s.lawyer_bps,
        s.signed_reference_encrypted AS signed_reference,s.valid_from::text AS valid_from,s.valid_until::text AS valid_until
        FROM sucumbencia_split_agreements s JOIN firm_user fu ON fu.firm_id=s.firm_id AND fu.id=s.member_id
        JOIN users u ON u.id=fu.user_id WHERE s.firm_id={firm_id} ORDER BY s.valid_from DESC,s.id DESC")
        .select_as::<SplitAgreement>().await
}

pub async fn create_split_agreement(firm_id: i64, input: NewSplitAgreement<'_>) -> laravel::Result<i64> {
    if input.firm_bps < 0
        || input.lawyer_bps < 0
        || input.firm_bps + input.lawyer_bps != 10000
        || input.signed_reference.trim().is_empty()
        || input.signed_reference.chars().count() > 120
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

async fn distribute_sucumbencia(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    event_id: i64,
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
            None,
            "holding",
            amount,
            "sucumbencia_pendente_rateio",
        )
        .await?;
        return Ok(());
    };
    let vinculo = tx
        .query("SELECT vinculo FROM firm_user WHERE firm_id=$1 AND id=$2 AND active FOR SHARE")
        .bind(firm_id)
        .bind(member_id)
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    match vinculo.as_str() {
        "autonomo" => {
            record_distribution(
                tx,
                firm_id,
                event_id,
                Some(member_id),
                "lawyer",
                amount,
                "honorarios_sucumbencia",
            )
            .await?
        }
        "socio" => record_distribution(tx, firm_id, event_id, None, "firm", amount, "honorarios_sucumbencia").await?,
        "empregado" | "associado" => {
            let agreement=tx.query("SELECT firm_bps,lawyer_bps FROM sucumbencia_split_agreements WHERE firm_id=$1 AND member_id=$2 AND valid_from<=$3::date AND (valid_until IS NULL OR valid_until>=$3::date) ORDER BY valid_from DESC,id DESC LIMIT 1")
                .bind(firm_id).bind(member_id).bind(paid_on).select_one_as::<(i32,i32)>().await?;
            if let Some((firm_bps, lawyer_bps)) = agreement {
                let firm_amount = ((i128::from(amount) * i128::from(firm_bps) + 5000) / 10000) as i64;
                let lawyer_amount = amount - firm_amount;
                record_distribution(
                    tx,
                    firm_id,
                    event_id,
                    None,
                    "firm",
                    firm_amount,
                    "honorarios_sucumbencia",
                )
                .await?;
                if lawyer_amount > 0 {
                    record_distribution(
                        tx,
                        firm_id,
                        event_id,
                        Some(member_id),
                        "lawyer",
                        lawyer_amount,
                        "sucumbencia_devida_advogado",
                    )
                    .await?;
                    let category = tx
                        .query(
                            "SELECT id FROM finance_categories WHERE firm_id=$1 AND code='sucumbencia_devida_advogado'",
                        )
                        .bind(firm_id)
                        .scalar::<i64>()
                        .await?
                        .ok_or_else(|| laravel::abort(500))?;
                    let _ = category;
                }
            } else {
                record_distribution(
                    tx,
                    firm_id,
                    event_id,
                    Some(member_id),
                    "holding",
                    amount,
                    "sucumbencia_pendente_rateio",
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

async fn record_distribution(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    event_id: i64,
    member_id: Option<i64>,
    owner: &str,
    amount: i64,
    category: &str,
) -> laravel::Result<()> {
    tx.query("INSERT INTO case_fee_distributions(firm_id,event_id,member_id,owner_kind,amount_cents,category_code) VALUES($1,$2,$3,$4,$5,$6)")
        .bind(firm_id).bind(event_id).bind(member_id).bind(owner).bind(amount).bind(category).insert().await?;
    Ok(())
}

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
            input.amount_cents.is_some_and(|n| n > 0) && input.success_bps.is_none()
        }
        "exito" => {
            input.success_bps.is_some_and(|n| (1..=10000).contains(&n))
                && input.amount_cents.is_none()
                && input.minimum_cents.is_none_or(|n| n > 0)
        }
        "hora" => input.hourly_config_id.is_some() && input.amount_cents.is_none() && input.success_bps.is_none(),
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

fn field_error(field: &str, message: &str) -> laravel::Error {
    let mut error = InvalidInput::new();
    error.add(field, message);
    error.into()
}
