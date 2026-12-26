use super::*;

const SPLITS: &str = "sucumbencia_split_agreements";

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
            signed_reference: shown(&row.signed_reference, SPLITS, row.id),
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
        signed_reference: shown(&row.signed_reference, SPLITS, row.id),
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
            e.client_contact_id,e.opposing_contact_id,e.responsible_membership_id,e.receivable_title_id,e.settlement_id,NULL::text AS fee_target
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
