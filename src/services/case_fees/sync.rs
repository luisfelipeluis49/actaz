use super::*;

pub(crate) async fn sync_event_after_title_settlement_tx(
    tx: &mut Transaction<'_>,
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
    tx: &mut Transaction<'_>,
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
