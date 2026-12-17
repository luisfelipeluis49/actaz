use super::*;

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

pub(super) async fn attach_titles(firm_id: i64, rows: Vec<StoredFeeEvent>) -> laravel::Result<Vec<FeeEvent>> {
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

pub(super) async fn event_titles(firm_id: i64, event_id: i64) -> laravel::Result<Vec<FeeEventTitle>> {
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
