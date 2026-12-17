use laravel::db::Transaction;

pub(super) fn map_charge_status(status: &str) -> &'static str {
    match status {
        "CONFIRMED" => "confirmado",
        "RECEIVED" => "recebido",
        "REFUNDED" | "CHARGEBACK_REQUESTED" | "CHARGEBACK_DISPUTE" => "refundado",
        "DELETED" | "CANCELED" => "cancelado",
        _ => "pendente",
    }
}

fn next_charge_status(current: &str, proposed: &str) -> String {
    match current {
        "recebido" => {
            if proposed == "refundado" {
                "refundado".to_owned()
            } else {
                "recebido".to_owned()
            }
        }
        "pago_simulado" => "pago_simulado".to_owned(),
        "pago_apos_cancelamento" => "pago_apos_cancelamento".to_owned(),
        "refundado" => "refundado".to_owned(),
        "requer_conciliacao" => "requer_conciliacao".to_owned(),
        "cancelado" => {
            if proposed == "recebido" || proposed == "pago_apos_cancelamento" {
                "pago_apos_cancelamento".to_owned()
            } else {
                "cancelado".to_owned()
            }
        }
        "cancelamento_pendente" => match proposed {
            "cancelado" => "cancelado".to_owned(),
            "erro" => "erro".to_owned(),
            "recebido" | "pago_apos_cancelamento" => "pago_apos_cancelamento".to_owned(),
            _ => "cancelamento_pendente".to_owned(),
        },
        "confirmado" => match proposed {
            "criando" | "aguardando_dados" | "pendente" | "erro" => "confirmado".to_owned(),
            _ => proposed.to_owned(),
        },
        "pendente" => match proposed {
            "criando" | "aguardando_dados" | "erro" => "pendente".to_owned(),
            _ => proposed.to_owned(),
        },
        "aguardando_dados" => match proposed {
            "criando" | "erro" => "aguardando_dados".to_owned(),
            _ => proposed.to_owned(),
        },
        _ => proposed.to_owned(),
    }
}

pub(crate) async fn transition_charge_status_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    charge_id: i64,
    proposed: &str,
    provider_charge_id: Option<&str>,
    error_code: Option<&str>,
) -> laravel::Result<String> {
    let current = tx
        .query("SELECT status,provider_charge_id FROM finance_charges WHERE firm_id=$1 AND id=$2 FOR UPDATE")
        .bind(firm_id)
        .bind(charge_id)
        .select_one_as::<(String, Option<String>)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if let (Some(saved), Some(received)) = (current.1.as_deref(), provider_charge_id)
        && saved != received
    {
        return Err(laravel::abort(409));
    }
    let next = next_charge_status(&current.0, proposed);
    tx.query("UPDATE finance_charges SET status=$1,provider_charge_id=COALESCE(provider_charge_id,$2),last_error_code=COALESCE($3,last_error_code),updated_at=now() WHERE firm_id=$4 AND id=$5")
        .bind(&next)
        .bind(provider_charge_id)
        .bind(error_code)
        .bind(firm_id)
        .bind(charge_id)
        .update()
        .await?;
    Ok(next)
}

pub(crate) async fn cancel_title_charges_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    title_id: i64,
) -> laravel::Result<()> {
    let charge_ids = tx.query("SELECT id FROM finance_charges WHERE firm_id=$1 AND title_id=$2 AND status IN ('criando','aguardando_dados','pendente','confirmado','erro') ORDER BY id FOR UPDATE")
        .bind(firm_id).bind(title_id).select_as::<(i64,)>().await?;
    for (charge_id,) in charge_ids {
        transition_charge_status_tx(tx, firm_id, charge_id, "cancelamento_pendente", None, None).await?;
        tx.query("UPDATE finance_charges SET cancellation_attempts=0,cancellation_next_attempt_at=now(),cancellation_error_code=NULL,updated_at=now() WHERE firm_id=$1 AND id=$2 AND status='cancelamento_pendente'")
            .bind(firm_id).bind(charge_id).update().await?;
    }
    Ok(())
}
