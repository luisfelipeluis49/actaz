//! Answers that decide what an agreed fee still has to bill (#519, ADR 0099), given after the record was made.
use super::*;
use crate::services::fee_billing::{EventTarget, Terms, chosen_target_tx};

/// The columns of a target: kind, month and instalment.
pub(super) fn stored_target(
    target: Option<EventTarget>,
) -> (Option<&'static str>, Option<laravel::time::civil::Date>, Option<i64>) {
    let Some(target) = target else {
        return (None, None, None);
    };
    let (kind, month, instalment) = target.columns();
    (Some(kind), month, instalment)
}

/// Says, or says again, to which month or instalment the amount of a contractual event belongs.
pub async fn set_event_target(
    firm_id: i64,
    (case_id, event_id): (i64, i64),
    chosen: &str,
    actor_id: i64,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        // The event gives back what it holds, so it can also take the same one again.
        store_target_tx(tx, (firm_id, case_id, event_id), None).await?;
        let amount = tx
            .query("SELECT amount_cents FROM case_fee_events WHERE firm_id=$1 AND legal_case_id=$2 AND id=$3")
            .bind(firm_id)
            .bind(case_id)
            .bind(event_id)
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let target = chosen_target_tx(tx, (firm_id, case_id), (Some(chosen), amount)).await?;
        store_target_tx(tx, (firm_id, case_id, event_id), target).await?;
        let kind = stored_target(target).0;
        audit_tx(
            tx,
            firm_id,
            actor_id,
            "finance.case_fee_event.target_set",
            "CaseFeeEvent",
            event_id,
            json!({"kind":kind}),
        )
        .await
    })
    .await
}

async fn store_target_tx(
    tx: &mut Transaction<'_>,
    (firm_id, case_id, event_id): (i64, i64, i64),
    target: Option<EventTarget>,
) -> laravel::Result<()> {
    let (kind, month, instalment) = stored_target(target);
    let changed = tx
        .query(
            "UPDATE case_fee_events SET fee_target=$4,fee_month=$5,fee_instalment_id=$6,updated_at=now()
             WHERE firm_id=$1 AND legal_case_id=$2 AND id=$3 AND event_kind='contratual' AND stage<>'cancelado'",
        )
        .bind(firm_id)
        .bind(case_id)
        .bind(event_id)
        .bind(kind)
        .bind(month)
        .bind(instalment)
        .update()
        .await?;
    if changed == 0 {
        return Err(laravel::abort(404));
    }
    Ok(())
}

/// What the new version says about the fees before it; nothing when it is not asked.
pub(super) async fn previous_fee_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: &NewAgreement<'_>,
    (version, client_id): (i32, Option<i64>),
) -> laravel::Result<Answer> {
    let before = terms_tx(tx, firm_id, input.case_id).await?;
    let (adds, replaced) = if is_asked(&before, input.fee_kind) {
        checked_answer(&before, input.previous_fee)?
    } else {
        (None, None)
    };
    let mut after = before.clone();
    after.push(Terms {
        version,
        fee_kind: input.fee_kind.to_owned(),
        amount_cents: input.amount_cents.unwrap_or(0),
        effective_on: input.effective_on.parse().map_err(|_| laravel::abort(422))?,
        adds,
        replaced: replaced.clone(),
        client_id,
    });
    ensure_one_payer(&before, &after)?;
    Ok((adds, replaced))
}

pub(super) fn version_list(versions: &[i32]) -> String {
    versions.iter().map(i32::to_string).collect::<Vec<_>>().join(",")
}

/// Answers for an old version, once. The version itself never changes.
pub async fn answer_previous_fee(
    firm_id: i64,
    (case_id, agreement_id): (i64, i64),
    said: PreviousFee<'_>,
    actor_id: i64,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        let version = tx
            .query(
                "SELECT version FROM case_fee_agreements WHERE firm_id=$1 AND legal_case_id=$2 AND id=$3
                   AND version>1 AND fee_kind<>'exito' AND adds_to_previous IS NULL",
            )
            .bind(firm_id)
            .bind(case_id)
            .bind(agreement_id)
            .scalar::<i32>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let (adds, replaced) = answer_for_tx(tx, firm_id, (case_id, version), said).await?;
        tx.query(
            "UPDATE case_fee_agreements SET adds_to_previous=$3,replaced_versions=string_to_array($4,',')::integer[]
             WHERE firm_id=$1 AND id=$2",
        )
        .bind(firm_id)
        .bind(agreement_id)
        .bind(adds)
        .bind(replaced.as_deref().map(version_list))
        .update()
        .await?;
        let action = "finance.case_fee_agreement.previous_fee_answered";
        let said = json!({"adds":adds});
        audit_tx(tx, firm_id, actor_id, action, "CaseFeeAgreement", agreement_id, said).await
    })
    .await
}

async fn answer_for_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    (case_id, version): (i64, i32),
    said: PreviousFee<'_>,
) -> laravel::Result<Answer> {
    let before = terms_tx(tx, firm_id, case_id).await?;
    let (adds, replaced) = checked_answer(&older_than(&before, version), said)?;
    let mut after = before.clone();
    for own in after.iter_mut().filter(|own| own.version == version) {
        (own.adds, own.replaced) = (adds, replaced.clone());
    }
    ensure_one_payer(&before, &after)?;
    Ok((adds, replaced))
}
