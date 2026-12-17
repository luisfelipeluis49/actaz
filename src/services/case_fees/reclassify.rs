use super::*;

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

pub(super) async fn reissue_unpaid_holding_events(
    tx: &mut Transaction<'_>,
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
