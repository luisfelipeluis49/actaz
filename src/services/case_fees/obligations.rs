use super::*;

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
    validate_reciprocal(&input)?;
    let evidence = input
        .evidence_reference
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(crypt::encrypt_string)
        .transpose()?;
    db::transaction(async |tx| create_reciprocal_tx(tx, firm_id, &input, evidence).await).await
}

/// Field-level checks for a reciprocal sucumbência, run before any encryption or DB access.
fn validate_reciprocal(input: &NewReciprocal<'_>) -> laravel::Result<()> {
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
    Ok(())
}

async fn create_reciprocal_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: &NewReciprocal<'_>,
    evidence: Option<String>,
) -> laravel::Result<i64> {
    lock_firm(tx, firm_id).await?;
    let (client, responsible_membership_id) = resolve_reciprocal_parties(tx, firm_id, input).await?;
    require_member(tx, firm_id, input.membership_id).await?;
    require_contact(tx, firm_id, client, "client").await?;
    require_contact(tx, firm_id, input.opposing_contact_id, "any").await?;
    let event = insert_reciprocal_event(tx, firm_id, input, responsible_membership_id, evidence).await?;
    insert_reciprocal_obligation(tx, firm_id, event, client, input).await?;
    record_transition(
        tx,
        firm_id,
        event,
        None,
        "previsao_condicional",
        input.recorded_on,
        input.evidence_reference,
        input.membership_id,
    )
    .await?;
    audit_tx(
        tx,
        firm_id,
        input.actor_id,
        "finance.case_fee_reciprocal.created",
        "CaseFeeEvent",
        event,
        json!({"kind":"sucumbencia_reciproca"}),
    )
    .await?;
    Ok(event)
}

/// Reads the case's client and returns it with the responsible member for the event.
async fn resolve_reciprocal_parties(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: &NewReciprocal<'_>,
) -> laravel::Result<(i64, i64)> {
    let (case_contact, case_responsible_user_id) = tx
        .query("SELECT contact_id,responsible_user_id FROM legal_cases WHERE firm_id=$1 AND id=$2 FOR UPDATE")
        .bind(firm_id)
        .bind(input.case_id)
        .select_one_as::<(Option<i64>, Option<i64>)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let client = case_contact.ok_or_else(|| laravel::abort(422))?;
    let responsible = resolve_responsible_member(tx, firm_id, input, case_responsible_user_id).await?;
    Ok((client, responsible))
}

/// Uses the explicit responsible member when given, otherwise the case's responsible user's active membership.
async fn resolve_responsible_member(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: &NewReciprocal<'_>,
    case_responsible_user_id: Option<i64>,
) -> laravel::Result<i64> {
    if let Some(member_id) = input.responsible_membership_id {
        require_member(tx, firm_id, member_id).await?;
        return Ok(member_id);
    }
    let Some(user_id) = case_responsible_user_id else {
        return Err(field_error(
            "responsible_membership_id",
            "Informe o advogado responsável pela sucumbência recíproca.",
        ));
    };
    tx.query("SELECT id FROM firm_user WHERE firm_id=$1 AND user_id=$2 AND active")
        .bind(firm_id)
        .bind(user_id)
        .scalar::<i64>()
        .await?
        .ok_or_else(|| {
            field_error(
                "responsible_membership_id",
                "Informe um advogado responsável ativo neste escritório.",
            )
        })
}

/// Inserts the sucumbência event row and returns its id.
async fn insert_reciprocal_event(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: &NewReciprocal<'_>,
    responsible_membership_id: i64,
    evidence: Option<String>,
) -> laravel::Result<i64> {
    tx.query("INSERT INTO case_fee_events(firm_id,legal_case_id,event_kind,amount_cents,recognition_on,opposing_contact_id,responsible_membership_id,evidence_reference_encrypted,created_by)
            VALUES($1,$2,'sucumbencia',$3,$4::date,$5,$6,$7,$8) RETURNING id").bind(firm_id).bind(input.case_id).bind(input.amount_to_firm_cents)
            .bind(input.recorded_on).bind(input.opposing_contact_id).bind(responsible_membership_id).bind(evidence).bind(input.membership_id).scalar::<i64>().await?.ok_or_else(||laravel::abort(500))
}

/// Inserts the client-side obligation amount for the event; its evidence is encrypted here.
async fn insert_reciprocal_obligation(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    event: i64,
    client: i64,
    input: &NewReciprocal<'_>,
) -> laravel::Result<()> {
    tx.query("INSERT INTO case_fee_reciprocal_obligations(firm_id,event_id,client_contact_id,amount_cents,recorded_on,evidence_reference_encrypted,created_by)
            VALUES($1,$2,$3,$4,$5::date,$6,$7)").bind(firm_id).bind(event).bind(client).bind(input.amount_from_client_cents).bind(input.recorded_on)
            .bind(input.evidence_reference.map(str::trim).filter(|v|!v.is_empty()).map(crypt::encrypt_string).transpose()?).bind(input.membership_id).insert().await?;
    Ok(())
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
            lifting_reference: shown(&row.lifting_reference, "case_fee_destaque_requests", row.id),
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
