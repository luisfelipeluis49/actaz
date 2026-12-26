//! Fee events as the pages show them.
use super::*;

pub async fn events(firm_id: i64, case_id: i64) -> laravel::Result<Vec<FeeEvent>> {
    let rows = db::query!(
        "SELECT e.id,e.legal_case_id,CASE WHEN lc.is_sealed THEN 'Processo restrito' ELSE COALESCE(lc.case_number,lc.title) END AS case_reference,
            e.agreement_id,e.event_kind,e.amount_cents::text AS amount_cents,e.stage,e.recognition_on::text AS recognition_on,
            e.client_contact_id,e.opposing_contact_id,e.responsible_membership_id,e.receivable_title_id,e.settlement_id,
            CASE e.fee_target WHEN 'mes' THEN 'Mês ' || to_char(e.fee_month,'MM/YYYY') WHEN 'nenhum' THEN 'Valor à parte'
              ELSE 'Parcela ' || part.number || ' de ' || part.total END AS fee_target
         FROM case_fee_events e JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
         LEFT JOIN case_fee_instalments part
           ON part.firm_id=e.firm_id AND part.id=e.fee_instalment_id AND part.removed_at IS NULL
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
            fee_target: row.fee_target,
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
            evidence_reference: row.evidence_reference.shown("case_fee_event_transitions", row.id),
        })
        .collect())
}
