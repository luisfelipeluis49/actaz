use super::*;

/// The event that a title belongs to, locked for update.
async fn lock_event_of_title_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    title_id: i64,
) -> laravel::Result<Option<(i64, String, String, i64, String)>> {
    tx.query(
        "SELECT e.id,e.stage,e.event_kind,e.legal_case_id,ft.owner_kind
        FROM case_fee_event_titles ft JOIN case_fee_events e ON e.firm_id=ft.firm_id AND e.id=ft.event_id
        WHERE ft.firm_id=$1 AND ft.finance_title_id=$2 FOR UPDATE OF e",
    )
    .bind(firm_id)
    .bind(title_id)
    .select_one_as::<(i64, String, String, i64, String)>()
    .await
}

/// Moves the event to `stage` with the lifecycle-sync trigger guard on; `settlement_id` is NULL to clear it.
async fn set_stage_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    event_id: i64,
    stage: &str,
    settlement_id: Option<i64>,
) -> laravel::Result<()> {
    tx.query("SELECT set_config('actaz.case_fee_lifecycle_sync','on',true)")
        .statement()
        .await?;
    tx.query("UPDATE case_fee_events SET stage=$1,settlement_id=$2,updated_at=now() WHERE firm_id=$3 AND id=$4")
        .bind(stage)
        .bind(settlement_id)
        .bind(firm_id)
        .bind(event_id)
        .update()
        .await?;
    tx.query("SELECT set_config('actaz.case_fee_lifecycle_sync','off',true)")
        .statement()
        .await?;
    Ok(())
}

/// True when every current title of the event is settled.
async fn all_titles_settled_tx(tx: &mut Transaction<'_>, firm_id: i64, event_id: i64) -> laravel::Result<bool> {
    let counts = tx.query("SELECT count(*)::bigint,count(*) FILTER (WHERE t.status<>'quitado')::bigint
        FROM case_fee_event_titles ft JOIN finance_titles t ON t.firm_id=ft.firm_id AND t.id=ft.finance_title_id
        WHERE ft.firm_id=$1 AND ft.event_id=$2
          AND NOT EXISTS(SELECT 1 FROM case_fee_event_titles child WHERE child.firm_id=ft.firm_id AND child.supersedes_id=ft.id)")
        .bind(firm_id).bind(event_id).select_one_as::<(i64,i64)>().await?.ok_or_else(||laravel::abort(500))?;
    Ok(counts.0 != 0 && counts.1 == 0)
}

/// The most recent active settlement among the event's titles.
async fn latest_settlement_id_tx(tx: &mut Transaction<'_>, firm_id: i64, event_id: i64) -> laravel::Result<i64> {
    tx.query(
        "SELECT s.id FROM case_fee_event_titles ft JOIN finance_title_settlements s
        ON s.firm_id=ft.firm_id AND s.title_id=ft.finance_title_id AND s.reversed_by_entry_id IS NULL
        WHERE ft.firm_id=$1 AND ft.event_id=$2 ORDER BY s.id DESC LIMIT 1",
    )
    .bind(firm_id)
    .bind(event_id)
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(500))
}

/// Marks the event as realized by its latest active settlement, recording the transition and the audit.
async fn realize_event_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    event_id: i64,
    kind: &str,
    paid_on: &str,
    (membership_id, actor_id): (i64, i64),
) -> laravel::Result<()> {
    let settlement_id = latest_settlement_id_tx(tx, firm_id, event_id).await?;
    set_stage_tx(tx, firm_id, event_id, "receita_realizada", Some(settlement_id)).await?;
    let note = Some("Todos os títulos do evento foram quitados");
    record_transition(
        tx,
        firm_id,
        event_id,
        Some("a_receber"),
        "receita_realizada",
        paid_on,
        note,
        membership_id,
    )
    .await?;
    let metadata = json!({"kind":kind,"to":"receita_realizada"});
    audit_tx(
        tx,
        firm_id,
        actor_id,
        "finance.case_fee_event.realized",
        "CaseFeeEvent",
        event_id,
        metadata,
    )
    .await?;
    Ok(())
}

pub(crate) async fn sync_event_after_title_settlement_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    title_id: i64,
    paid_on: &str,
    membership_id: i64,
    actor_id: i64,
) -> laravel::Result<()> {
    let Some((event_id, stage, kind, case_id, _)) = lock_event_of_title_tx(tx, firm_id, title_id).await? else {
        return Ok(());
    };
    if stage != "a_receber" || !all_titles_settled_tx(tx, firm_id, event_id).await? {
        return Ok(());
    }
    realize_event_tx(tx, firm_id, event_id, &kind, paid_on, (membership_id, actor_id)).await?;
    if kind == "sucumbencia" {
        distribute_realized_sucumbencia(tx, firm_id, event_id, case_id, paid_on, membership_id, actor_id).await?;
    }
    Ok(())
}

/// The lawyer's payout must not have been paid yet.
async fn ensure_payout_unsettled_tx(tx: &mut Transaction<'_>, firm_id: i64, payable_id: i64) -> laravel::Result<()> {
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
    Ok(())
}

/// The lawyer's latest live payable of the event, if any.
async fn lawyer_payable_id_tx(tx: &mut Transaction<'_>, firm_id: i64, event_id: i64) -> laravel::Result<Option<i64>> {
    tx.query(
        "SELECT d.finance_title_id FROM case_fee_distributions d
                JOIN finance_titles t ON t.firm_id=d.firm_id AND t.id=d.finance_title_id
                WHERE d.firm_id=$1 AND d.event_id=$2 AND d.owner_kind='lawyer' AND t.status<>'cancelado'
                ORDER BY d.id DESC LIMIT 1",
    )
    .bind(firm_id)
    .bind(event_id)
    .scalar::<i64>()
    .await
}

/// A lawyer's payable can only be cancelled while it is unpaid; reversing the receipt cancels it.
async fn cancel_lawyer_payable_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    title_id: i64,
    event_id: i64,
    actor_id: i64,
) -> laravel::Result<()> {
    let still_open = tx
        .query("SELECT EXISTS(SELECT 1 FROM finance_titles WHERE firm_id=$1 AND id=$2 AND status<>'quitado')")
        .bind(firm_id)
        .bind(title_id)
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    if !still_open {
        return Ok(());
    }
    let Some(payable_id) = lawyer_payable_id_tx(tx, firm_id, event_id).await? else {
        return Ok(());
    };
    ensure_payout_unsettled_tx(tx, firm_id, payable_id).await?;
    finance::cancel_title_in_transaction(
        tx,
        firm_id,
        payable_id,
        "Estorno de recebimento de sucumbência",
        actor_id,
    )
    .await
}

/// Reopens the event for receipt, recording the transition and the audit.
async fn reopen_event_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    event_id: i64,
    kind: &str,
    reversed_on: &str,
    (membership_id, actor_id): (i64, i64),
) -> laravel::Result<()> {
    set_stage_tx(tx, firm_id, event_id, "a_receber", None).await?;
    let note = Some("Estorno de baixa; evento parcialmente recebido");
    record_transition(
        tx,
        firm_id,
        event_id,
        Some("receita_realizada"),
        "a_receber",
        reversed_on,
        note,
        membership_id,
    )
    .await?;
    let metadata = json!({"kind":kind,"from":"receita_realizada","to":"a_receber"});
    audit_tx(
        tx,
        firm_id,
        actor_id,
        "finance.case_fee_event.reopened",
        "CaseFeeEvent",
        event_id,
        metadata,
    )
    .await
}

pub(crate) async fn sync_event_after_title_reversal_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    title_id: i64,
    reversed_on: &str,
    membership_id: i64,
    actor_id: i64,
) -> laravel::Result<()> {
    let Some((event_id, stage, kind, _, owner)) = lock_event_of_title_tx(tx, firm_id, title_id).await? else {
        return Ok(());
    };
    if owner == "lawyer" {
        cancel_lawyer_payable_tx(tx, firm_id, title_id, event_id, actor_id).await?;
    }
    if stage != "receita_realizada" || none_unsettled_tx(tx, firm_id, event_id).await? {
        return Ok(());
    }
    reopen_event_tx(tx, firm_id, event_id, &kind, reversed_on, (membership_id, actor_id)).await
}

/// True when no current title of the event is left unsettled (the reopen check inverted).
async fn none_unsettled_tx(tx: &mut Transaction<'_>, firm_id: i64, event_id: i64) -> laravel::Result<bool> {
    let unsettled = tx.query("SELECT EXISTS(SELECT 1 FROM case_fee_event_titles ft JOIN finance_titles t ON t.firm_id=ft.firm_id AND t.id=ft.finance_title_id
        WHERE ft.firm_id=$1 AND ft.event_id=$2 AND t.status<>'quitado'
          AND NOT EXISTS(SELECT 1 FROM case_fee_event_titles child WHERE child.firm_id=ft.firm_id AND child.supersedes_id=ft.id))")
        .bind(firm_id).bind(event_id).scalar::<bool>().await?.unwrap_or(false);
    Ok(!unsettled)
}
