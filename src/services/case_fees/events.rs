use super::*;
use crate::services::fee_billing::{EventTarget, chosen_target_tx, ensure_event_is_new_tx};

pub async fn create_event(firm_id: i64, input: NewFeeEvent<'_>) -> laravel::Result<i64> {
    validate_new_event(&input)?;
    let evidence = input
        .evidence_reference
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(crypt::encrypt_string)
        .transpose()?;
    db::transaction(async |tx| create_event_tx(tx, firm_id, &input, evidence).await).await
}

/// Field-level checks for a new fee event, run before any encryption or DB access.
fn validate_new_event(input: &NewFeeEvent<'_>) -> laravel::Result<()> {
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
    Ok(())
}

async fn create_event_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: &NewFeeEvent<'_>,
    evidence: Option<String>,
) -> laravel::Result<i64> {
    lock_firm(tx, firm_id).await?;
    let case_contact = check_case_and_agreement(tx, firm_id, input).await?;
    check_event_parties(tx, firm_id, input, case_contact).await?;
    let target = event_target_tx(tx, firm_id, input).await?;
    let id = insert_fee_event(tx, firm_id, input, (case_contact, target), evidence).await?;
    record_transition(
        tx,
        firm_id,
        id,
        None,
        "previsao_condicional",
        input.recognition_on,
        input.evidence_reference,
        input.membership_id,
    )
    .await?;
    audit_tx(
        tx,
        firm_id,
        input.actor_id,
        "finance.case_fee_event.created",
        "CaseFeeEvent",
        id,
        json!({"kind":input.kind,"stage":"previsao_condicional"}),
    )
    .await?;
    Ok(id)
}

/// What a contractual amount stands for, when the case has a monthly or a fixed fee.
async fn event_target_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: &NewFeeEvent<'_>,
) -> laravel::Result<Option<EventTarget>> {
    if input.kind != "contratual" {
        return Ok(None);
    }
    chosen_target_tx(tx, (firm_id, input.case_id), (input.fee_target, input.amount_cents)).await
}

/// Loads the case's contact, checks the acting member and any agreement's compatibility with the kind.
async fn check_case_and_agreement(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: &NewFeeEvent<'_>,
) -> laravel::Result<Option<i64>> {
    let case_contact = tx
        .query("SELECT contact_id FROM legal_cases WHERE firm_id=$1 AND id=$2 FOR UPDATE")
        .bind(firm_id)
        .bind(input.case_id)
        .scalar::<Option<i64>>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    require_member(tx, firm_id, input.membership_id).await?;
    if let Some(id) = input.agreement_id {
        let agreement_kind = tx
            .query("SELECT fee_kind FROM case_fee_agreements WHERE firm_id=$1 AND legal_case_id=$2 AND id=$3")
            .bind(firm_id)
            .bind(input.case_id)
            .bind(id)
            .scalar::<String>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let compatible = match input.kind {
            "contratual" => ["contratual_fixo", "contratual_mensal", "hora"].contains(&agreement_kind.as_str()),
            "exito" => agreement_kind == "exito",
            _ => false,
        };
        if !compatible {
            return Err(field_error(
                "agreement_id",
                "O acordo não corresponde à natureza do evento.",
            ));
        }
    }
    Ok(case_contact)
}

/// Validates linked contacts, the client/sucumbência party rules and the responsible member.
async fn check_event_parties(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: &NewFeeEvent<'_>,
    case_contact: Option<i64>,
) -> laravel::Result<()> {
    for contact in [input.client_contact_id, input.opposing_contact_id]
        .into_iter()
        .flatten()
    {
        require_contact(tx, firm_id, contact, "any").await?;
    }
    if input.kind != "sucumbencia" && input.client_contact_id.or(case_contact).is_none() {
        return Err(field_error("client_contact_id", "Vincule o cliente ao honorário."));
    }
    if input.kind == "sucumbencia" && input.client_contact_id.is_some() {
        return Err(field_error(
            "client_contact_id",
            "A sucumbência é vinculada à parte devedora.",
        ));
    }
    if input.kind == "sucumbencia" && input.opposing_contact_id.is_none() {
        return Err(field_error(
            "opposing_contact_id",
            "Vincule a parte devedora da sucumbência.",
        ));
    }
    if let Some(member) = input.responsible_membership_id {
        require_member(tx, firm_id, member).await?;
    }
    Ok(())
}

/// Inserts the fee event row; a sucumbência has no client contact, so its client is left NULL.
async fn insert_fee_event(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: &NewFeeEvent<'_>,
    (case_contact, target): (Option<i64>, Option<EventTarget>),
    evidence: Option<String>,
) -> laravel::Result<i64> {
    let (kind, month, instalment) = stored_target(target);
    let client = if input.kind == "sucumbencia" {
        None
    } else {
        input.client_contact_id.or(case_contact)
    };
    tx.query("INSERT INTO case_fee_events(firm_id,legal_case_id,agreement_id,event_kind,amount_cents,recognition_on,client_contact_id,opposing_contact_id,responsible_membership_id,evidence_reference_encrypted,created_by,fee_target,fee_month,fee_instalment_id)
            VALUES($1,$2,$3,$4,$5,$6::date,$7,$8,$9,$10,$11,$12,$13,$14) RETURNING id")
        .bind(firm_id).bind(input.case_id).bind(input.agreement_id).bind(input.kind).bind(input.amount_cents).bind(input.recognition_on)
        .bind(client)
        .bind(input.opposing_contact_id).bind(input.responsible_membership_id).bind(evidence).bind(input.membership_id)
        .bind(kind).bind(month).bind(instalment)
        .scalar::<i64>().await?.ok_or_else(|| laravel::abort(500))
}

/// Stage and reference checks for a transition, run before any encryption or DB access.
fn validate_transition(
    to_stage: &str,
    transitioned_on: &str,
    evidence_reference: &str,
    cancel_reason: Option<&str>,
) -> laravel::Result<()> {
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
    Ok(())
}

/// Arguments for a stage transition, bundled so the transaction helpers stay small.
struct TransitionRequest<'a> {
    firm_id: i64,
    event_id: i64,
    to_stage: &'a str,
    transitioned_on: &'a str,
    evidence_reference: &'a str,
    cancellation: Option<String>,
    membership_id: i64,
    actor_id: i64,
}

/// Event fields read under row lock during a transition.
struct LockedEvent {
    case_id: i64,
    kind: String,
    amount: i64,
    from: String,
    client: Option<i64>,
    opposing: Option<i64>,
    responsible: Option<i64>,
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
    validate_transition(to_stage, transitioned_on, evidence_reference, cancel_reason)?;
    let cancellation = cancel_reason.map(str::trim).map(crypt::encrypt_string).transpose()?;
    let req = TransitionRequest {
        firm_id,
        event_id,
        to_stage,
        transitioned_on,
        evidence_reference,
        cancellation,
        membership_id,
        actor_id,
    };
    db::transaction(async |tx| run_transition_tx(tx, req).await).await
}

async fn run_transition_tx(tx: &mut Transaction<'_>, req: TransitionRequest<'_>) -> laravel::Result<Option<i64>> {
    lock_firm(tx, req.firm_id).await?;
    let ev = lock_event_for_transition(tx, &req).await?;
    if req.to_stage == "cancelado" {
        ensure_not_realized(tx, req.firm_id, req.event_id).await?;
    }
    let primary_title = match (ev.from.as_str(), req.to_stage) {
        ("previsao_condicional", "a_receber") => {
            ensure_event_is_new_tx(tx, (req.firm_id, req.event_id)).await?;
            Some(open_receivables(tx, &req, &ev).await?)
        }
        ("previsao_condicional", "cancelado") | ("a_receber", "cancelado") => {
            cancel_event(tx, &req, &ev.from).await?;
            None
        }
        _ => return Err(field_error("stage", "Essa transição não é permitida.")),
    };
    record_transition(
        tx,
        req.firm_id,
        req.event_id,
        Some(&ev.from),
        req.to_stage,
        req.transitioned_on,
        Some(req.evidence_reference),
        req.membership_id,
    )
    .await?;
    audit_tx(
        tx,
        req.firm_id,
        req.actor_id,
        "finance.case_fee_event.transitioned",
        "CaseFeeEvent",
        req.event_id,
        json!({"kind":ev.kind,"from":ev.from,"to":req.to_stage}),
    )
    .await?;
    Ok(primary_title)
}

/// Locks the event's case, checks the acting member, then locks and reads the event row.
async fn lock_event_for_transition(
    tx: &mut Transaction<'_>,
    req: &TransitionRequest<'_>,
) -> laravel::Result<LockedEvent> {
    let case_id = tx
        .query("SELECT legal_case_id FROM case_fee_events WHERE firm_id=$1 AND id=$2")
        .bind(req.firm_id)
        .bind(req.event_id)
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    tx.query("SELECT id FROM legal_cases WHERE firm_id=$1 AND id=$2 FOR UPDATE")
        .bind(req.firm_id)
        .bind(case_id)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    require_member(tx, req.firm_id, req.membership_id).await?;
    let (kind, amount, from, client, opposing, responsible) = tx
        .query(
            "SELECT event_kind,amount_cents,stage,client_contact_id,opposing_contact_id,responsible_membership_id
            FROM case_fee_events WHERE firm_id=$1 AND id=$2 FOR UPDATE",
        )
        .bind(req.firm_id)
        .bind(req.event_id)
        .select_one_as::<(String, i64, String, Option<i64>, Option<i64>, Option<i64>)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    Ok(LockedEvent {
        case_id,
        kind,
        amount,
        from,
        client,
        opposing,
        responsible,
    })
}

/// Rejects cancelling an event that already has a realized transition.
async fn ensure_not_realized(tx: &mut Transaction<'_>, firm_id: i64, event_id: i64) -> laravel::Result<()> {
    let realized = tx.query("SELECT EXISTS(SELECT 1 FROM case_fee_event_transitions WHERE firm_id=$1 AND event_id=$2 AND to_stage='receita_realizada')")
        .bind(firm_id).bind(event_id).scalar::<bool>().await?.unwrap_or(false);
    if realized {
        return Err(field_error(
            "stage",
            "Um evento já realizado não pode ser cancelado; use o estorno do Financeiro para revisar as baixas.",
        ));
    }
    Ok(())
}

/// Creates the event's receivable titles; the firm's title (or else the first) is the primary one.
async fn create_open_titles_tx(
    tx: &mut Transaction<'_>,
    req: &TransitionRequest<'_>,
    ev: &LockedEvent,
    specs: Vec<EventTitleSpec>,
    contact: Option<i64>,
) -> laravel::Result<i64> {
    let mut first = None;
    for spec in specs {
        let id = create_event_receivable_title(
            tx,
            req.firm_id,
            req.event_id,
            ev.case_id,
            spec,
            contact,
            req.transitioned_on,
            req.membership_id,
            req.actor_id,
            None,
        )
        .await?;
        if first.is_none() || spec.owner == "firm" {
            first = Some(id);
        }
    }
    first.ok_or_else(|| laravel::abort(500))
}

/// Points the event at its receivable title and moves it to `a_receber`.
async fn mark_receivable_tx(
    tx: &mut Transaction<'_>,
    req: &TransitionRequest<'_>,
    primary: i64,
) -> laravel::Result<()> {
    tx.query("UPDATE case_fee_events SET stage='a_receber',receivable_title_id=$1,settlement_id=NULL,updated_at=now() WHERE firm_id=$2 AND id=$3")
        .bind(primary).bind(req.firm_id).bind(req.event_id).update().await?;
    Ok(())
}

/// Creates the receivable title(s) for a conditional event and points the event at the primary one.
async fn open_receivables(
    tx: &mut Transaction<'_>,
    req: &TransitionRequest<'_>,
    ev: &LockedEvent,
) -> laravel::Result<i64> {
    let specs = title_specs(
        tx,
        req.firm_id,
        &ev.kind,
        ev.amount,
        ev.responsible,
        req.transitioned_on,
    )
    .await?;
    let contact = if ev.kind == "sucumbencia" {
        ev.opposing
    } else {
        ev.client
    };
    let primary = create_open_titles_tx(tx, req, ev, specs, contact).await?;
    mark_receivable_tx(tx, req, primary).await?;
    Ok(primary)
}

/// Cancels the event, first cancelling its open titles when it was already a receivable.
async fn cancel_event(tx: &mut Transaction<'_>, req: &TransitionRequest<'_>, from: &str) -> laravel::Result<()> {
    if from == "a_receber" {
        cancel_current_titles(tx, req.firm_id, req.event_id, req.actor_id).await?;
    }
    tx.query("UPDATE case_fee_events SET stage='cancelado',cancel_reason_encrypted=$1,updated_at=now() WHERE firm_id=$2 AND id=$3")
        .bind(req.cancellation.clone()).bind(req.firm_id).bind(req.event_id).update().await?;
    Ok(())
}

/// Cancels every current title of an event while the case-fee cancel guard is switched on.
async fn cancel_current_titles(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    event_id: i64,
    actor_id: i64,
) -> laravel::Result<()> {
    let titles = current_event_title_ids(tx, firm_id, event_id).await?;
    if titles.is_empty() {
        return Err(laravel::abort(422));
    }
    tx.query("SELECT set_config('actaz.case_fee_title_cancel','on',true)")
        .statement()
        .await?;
    let generic_reason = format!("Cancelado via evento de honorários #{event_id}");
    for title_id in titles {
        finance::cancel_title_in_transaction(tx, firm_id, title_id, &generic_reason, actor_id).await?;
    }
    tx.query("SELECT set_config('actaz.case_fee_title_cancel','off',true)")
        .statement()
        .await?;
    Ok(())
}
