//! Answers that decide what an agreed fee still has to bill (#519, ADR 0099), given after the record was made.
use super::*;
use crate::services::fee_billing::{EventTarget, chosen_target_tx};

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

/// A new version, other than a success fee, says whether it replaces the fee before it: a monthly or fixed one, or, for
/// a new monthly or fixed fee, also the hours. A success fee never counts, and a new price for hours replaces the old.
pub(super) async fn previous_fee_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: &NewAgreement<'_>,
) -> laravel::Result<Option<bool>> {
    let asked = input.fee_kind != "exito"
        && tx
            .query(
                "SELECT EXISTS(SELECT 1 FROM case_fee_agreements WHERE firm_id=$1 AND legal_case_id=$2
                   AND (fee_kind IN ('contratual_fixo','contratual_mensal') OR (fee_kind='hora' AND $3<>'hora')))",
            )
            .bind(firm_id)
            .bind(input.case_id)
            .bind(input.fee_kind)
            .scalar::<bool>()
            .await?
            .unwrap_or(false);
    if asked && input.adds_to_previous.is_none() {
        return Err(field_error(
            "previous_fee",
            "Diga se este valor substitui o anterior ou se soma a ele.",
        ));
    }
    Ok(input.adds_to_previous.filter(|_| asked))
}

/// Answers for an old version, once. The version itself never changes.
pub async fn answer_previous_fee(
    firm_id: i64,
    (case_id, agreement_id): (i64, i64),
    adds: bool,
    actor_id: i64,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        let changed = tx
            .query(
                "UPDATE case_fee_agreements SET adds_to_previous=$4
                 WHERE firm_id=$1 AND legal_case_id=$2 AND id=$3 AND version>1 AND fee_kind<>'exito'
                   AND adds_to_previous IS NULL",
            )
            .bind(firm_id)
            .bind(case_id)
            .bind(agreement_id)
            .bind(adds)
            .update()
            .await?;
        if changed == 0 {
            return Err(laravel::abort(404));
        }
        audit_tx(
            tx,
            firm_id,
            actor_id,
            "finance.case_fee_agreement.previous_fee_answered",
            "CaseFeeAgreement",
            agreement_id,
            json!({"adds":adds}),
        )
        .await
    })
    .await
}
