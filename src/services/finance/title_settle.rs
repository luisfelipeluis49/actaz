use laravel::crypt::{self};
use laravel::db::{self, Transaction};
use laravel::validation::InvalidInput;
use serde_json::json;

use super::*;

pub async fn settle_title(firm_id: i64, title_id: i64, input: NewSettlement<'_>) -> laravel::Result<i64> {
    db::transaction(async |tx| settle_title_tx(tx, firm_id, title_id, input).await).await
}

pub struct ProviderSettlement<'a> {
    pub provider: &'a str,
    pub provider_payment_id: &'a str,
    pub charge_id: i64,
    pub net_cents: i64,
}

pub enum ProviderSettlementOutcome {
    Settled(i64),
    RequiresReconciliation { late_after_cancellation: bool },
}

pub async fn settle_provider_charge(
    firm_id: i64,
    title_id: i64,
    input: NewSettlement<'_>,
    provider: ProviderSettlement<'_>,
) -> laravel::Result<i64> {
    db::transaction(async |tx| {
        match settle_title_tx_source(tx, firm_id, title_id, input, "client", None, Some(provider)).await? {
            ProviderSettlementOutcome::Settled(entry_id) => Ok(entry_id),
            ProviderSettlementOutcome::RequiresReconciliation { .. } => {
                let mut errors = InvalidInput::new();
                errors.add("title_id", "Este recebimento exige conciliação manual.");
                Err(errors.into())
            }
        }
    })
    .await
}

/// Books a provider receipt inside the caller's transaction so the receipt, fee, charge, and inbox commit together.
pub async fn settle_provider_charge_in_transaction(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    title_id: i64,
    input: NewSettlement<'_>,
    provider: ProviderSettlement<'_>,
) -> laravel::Result<ProviderSettlementOutcome> {
    settle_title_tx_source(tx, firm_id, title_id, input, "client", None, Some(provider)).await
}

pub(crate) async fn settle_title_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    title_id: i64,
    input: NewSettlement<'_>,
) -> laravel::Result<i64> {
    settlement_entry_id(settle_title_tx_source(tx, firm_id, title_id, input, "client", None, None).await?)
}

pub(crate) async fn settle_title_from_opponent_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    title_id: i64,
    expense_id: i64,
    input: NewSettlement<'_>,
) -> laravel::Result<i64> {
    settlement_entry_id(
        settle_title_tx_source(tx, firm_id, title_id, input, "opposing_party", Some(expense_id), None).await?,
    )
}

fn settlement_entry_id(outcome: ProviderSettlementOutcome) -> laravel::Result<i64> {
    match outcome {
        ProviderSettlementOutcome::Settled(entry_id) => Ok(entry_id),
        ProviderSettlementOutcome::RequiresReconciliation { .. } => {
            let mut errors = InvalidInput::new();
            errors.add("title_id", "Este título não pode receber baixa.");
            Err(errors.into())
        }
    }
}

async fn settle_title_tx_source(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    title_id: i64,
    input: NewSettlement<'_>,
    source: &str,
    opposing_expense_id: Option<i64>,
    provider: Option<ProviderSettlement<'_>>,
) -> laravel::Result<ProviderSettlementOutcome> {
    if input.principal_cents <= 0 || input.acrescimo_cents < 0 || input.desconto_cents < 0 {
        let mut errors = InvalidInput::new();
        errors.add(
            "principal_brl",
            "Informe valores positivos ou zero para acréscimos e descontos.",
        );
        return Err(errors.into());
    }
    let Some(amount) = input
        .principal_cents
        .checked_add(input.acrescimo_cents)
        .and_then(|value| value.checked_sub(input.desconto_cents))
        .filter(|value| *value > 0)
    else {
        let mut errors = InvalidInput::new();
        errors.add("principal_brl", "O valor líquido da baixa deve ser maior que zero.");
        return Err(errors.into());
    };
    if let Some(provider) = provider.as_ref()
        && (provider.net_cents < 0 || provider.net_cents > amount)
    {
        let mut errors = InvalidInput::new();
        errors.add("principal_brl", "O valor líquido informado pelo provedor é inválido.");
        return Err(errors.into());
    }
    let encrypted = crypt::encrypt_string("Baixa de título")?;
    tx.query("SELECT id FROM firms WHERE id=$1 FOR UPDATE")
        .bind(firm_id)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    let snapshot = tx
        .query("SELECT category_id, kind, competence_month::text FROM finance_titles WHERE firm_id=$1 AND id=$2")
        .bind(firm_id)
        .bind(title_id)
        .select_one_as::<(i64, String, String)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let category = tx
        .query("SELECT nature,code,active FROM finance_categories WHERE firm_id=$1 AND id=$2 FOR SHARE")
        .bind(firm_id)
        .bind(snapshot.0)
        .select_one_as::<(String, String, bool)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let account = tx
        .query("SELECT kind,active FROM finance_accounts WHERE firm_id=$1 AND id=$2 FOR SHARE")
        .bind(firm_id)
        .bind(input.account_id)
        .select_one_as::<(String, bool)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if !account.1 || !category.2 {
        let mut errors = InvalidInput::new();
        errors.add("account_id", "Selecione uma conta e categoria ativas.");
        return Err(errors.into());
    }
    let title = tx
        .query("SELECT amount_cents,status,kind,category_id,competence_month::text FROM finance_titles WHERE firm_id=$1 AND id=$2 FOR UPDATE")
        .bind(firm_id)
        .bind(title_id)
        .select_one_as::<(i64, String, String, i64, String)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    crate::services::case_expenses::lock_title_expenses_tx(tx, firm_id, title_id).await?;
    let sucumbencia_title = tx
        .query("SELECT EXISTS(SELECT 1 FROM case_fee_event_titles ft JOIN case_fee_events e ON e.firm_id=ft.firm_id AND e.id=ft.event_id
            WHERE ft.firm_id=$1 AND ft.finance_title_id=$2 AND e.event_kind='sucumbencia')")
        .bind(firm_id)
        .bind(title_id)
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    if sucumbencia_title && input.desconto_cents > 0 {
        let mut errors = InvalidInput::new();
        errors.add(
            "desconto_brl",
            "Não aplique descontos em honorários de sucumbência; os valores recíprocos devem permanecer independentes.",
        );
        return Err(errors.into());
    }
    let provider_charge_status = if let Some(provider) = provider.as_ref() {
        Some(
            tx.query("SELECT status FROM finance_charges WHERE firm_id=$1 AND id=$2 AND title_id=$3 FOR UPDATE")
                .bind(firm_id)
                .bind(provider.charge_id)
                .bind(title_id)
                .scalar::<String>()
                .await?
                .ok_or_else(|| laravel::abort(404))?,
        )
    } else {
        None
    };
    if let Some(provider) = provider.as_ref()
        && let Some(entry_id) = tx
            .query("SELECT entry_id FROM finance_charge_settlements WHERE firm_id=$1 AND provider=$2 AND provider_payment_id=$3 AND kind='receipt'")
            .bind(firm_id)
            .bind(provider.provider)
            .bind(provider.provider_payment_id)
            .scalar::<i64>()
            .await?
    {
        return Ok(ProviderSettlementOutcome::Settled(entry_id));
    }
    let late_after_cancellation = provider_charge_status
        .as_deref()
        .is_some_and(|status| matches!(status, "cancelado" | "cancelamento_pendente" | "pago_apos_cancelamento"));
    if late_after_cancellation {
        return Ok(ProviderSettlementOutcome::RequiresReconciliation {
            late_after_cancellation: true,
        });
    }
    if provider_charge_status.as_deref().is_some_and(|status| {
        matches!(
            status,
            "recebido" | "pago_simulado" | "refundado" | "requer_conciliacao"
        )
    }) {
        return Ok(ProviderSettlementOutcome::RequiresReconciliation {
            late_after_cancellation: false,
        });
    }
    let expected_direction = if title.2 == "pagar" { "saida" } else { "entrada" };
    if title.1 == "cancelado"
        || expected_title_nature(&title.2, &category.1).is_none_or(|expected| category.0 != expected)
    {
        let mut errors = InvalidInput::new();
        errors.add("title_id", "Este título não pode receber baixa.");
        return Err(errors.into());
    }
    if provider.is_some() && (title.2 != "receber" || !matches!(title.1.as_str(), "aberto" | "parcial")) {
        return Ok(ProviderSettlementOutcome::RequiresReconciliation {
            late_after_cancellation: false,
        });
    }
    if provider.is_some() && account.0 != "banco" {
        let mut errors = InvalidInput::new();
        errors.add("account_id", "Selecione uma conta bancária ativa.");
        return Err(errors.into());
    }
    if title.1 == "cancelado" {
        let mut errors = InvalidInput::new();
        errors.add("title_id", "Este título não pode receber baixa.");
        return Err(errors.into());
    }
    let paid = tx
        .query("SELECT COALESCE(sum(principal_cents),0)::bigint FROM finance_title_settlements WHERE firm_id=$1 AND title_id=$2 AND reversed_by_entry_id IS NULL")
        .bind(firm_id)
        .bind(title_id)
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
    if paid
        .checked_add(input.principal_cents)
        .is_none_or(|total| total > title.0)
    {
        if provider.is_some() {
            return Ok(ProviderSettlementOutcome::RequiresReconciliation {
                late_after_cancellation: false,
            });
        }
        let mut errors = InvalidInput::new();
        errors.add("principal_brl", "A baixa excede o saldo do título.");
        return Err(errors.into());
    }
    let link = tx
        .query("SELECT contact_id,legal_case_id FROM finance_title_links WHERE firm_id=$1 AND title_id=$2")
        .bind(firm_id)
        .bind(title_id)
        .select_one_as::<(Option<i64>, Option<i64>)>()
        .await?;
    let entry_id = tx
        .query("INSERT INTO finance_entries (firm_id,account_id,category_id,amount_cents,direction,occurred_on,competence_month,description,created_by) VALUES ($1,$2,$3,$4,$5,$6::date,$7::date,$8,$9) RETURNING id")
        .bind(firm_id)
        .bind(input.account_id)
        .bind(title.3)
        .bind(amount)
        .bind(expected_direction)
        .bind(input.paid_on)
        .bind(&title.4)
        .bind(&encrypted)
        .bind(input.created_by)
        .insert_returning_id()
        .await?
        .ok_or_else(|| laravel::abort(500))?;
    if let Some((contact_id, legal_case_id)) = link {
        tx.query("INSERT INTO finance_entry_links(firm_id,entry_id,contact_id,legal_case_id) VALUES($1,$2,$3,$4)")
            .bind(firm_id)
            .bind(entry_id)
            .bind(contact_id)
            .bind(legal_case_id)
            .insert()
            .await?;
    }
    let settlement_id = tx
        .query("INSERT INTO finance_title_settlements(firm_id,title_id,entry_id,principal_cents,acrescimo_cents,desconto_cents,paid_on) VALUES($1,$2,$3,$4,$5,$6,$7::date) RETURNING id")
        .bind(firm_id)
        .bind(title_id)
        .bind(entry_id)
        .bind(input.principal_cents)
        .bind(input.acrescimo_cents)
        .bind(input.desconto_cents)
        .bind(input.paid_on)
        .insert_returning_id()
        .await?
        .ok_or_else(|| laravel::abort(500))?;
    crate::services::case_expenses::allocate_settlement_tx(
        tx,
        firm_id,
        title_id,
        settlement_id,
        input.principal_cents,
        source,
        opposing_expense_id,
    )
    .await?;
    crate::services::case_expenses::sync_title_lifecycle_tx(tx, firm_id, title_id).await?;
    crate::services::case_fees::sync_event_after_title_settlement_tx(
        tx,
        firm_id,
        title_id,
        input.paid_on,
        input.created_by,
        input.audit_user_id,
    )
    .await?;
    if let Some(provider) = provider.as_ref() {
        tx.query("INSERT INTO finance_charge_settlements(firm_id,charge_id,provider,provider_payment_id,kind,entry_id) VALUES($1,$2,$3,$4,'receipt',$5)")
            .bind(firm_id)
            .bind(provider.charge_id)
            .bind(provider.provider)
            .bind(provider.provider_payment_id)
            .bind(entry_id)
            .insert()
            .await?;
        let fee_cents = amount - provider.net_cents;
        if fee_cents > 0 {
            let fee_category_id = tx
                .query("SELECT id FROM finance_categories WHERE firm_id=$1 AND code='tarifas_bancarias' AND nature='despesa' AND active=TRUE")
                .bind(firm_id)
                .scalar::<i64>()
                .await?
                .ok_or_else(|| laravel::abort(500))?;
            let fee_description = crypt::encrypt_string("Tarifa bancária — cobrança via provedor")?;
            let fee_entry_id = tx
                .query("INSERT INTO finance_entries(firm_id,account_id,category_id,amount_cents,direction,occurred_on,competence_month,description,created_by) VALUES($1,$2,$3,$4,'saida',$5::date,$6::date,$7,$8) RETURNING id")
                .bind(firm_id)
                .bind(input.account_id)
                .bind(fee_category_id)
                .bind(fee_cents)
                .bind(input.paid_on)
                .bind(&title.4)
                .bind(fee_description)
                .bind(input.created_by)
                .insert_returning_id()
                .await?
                .ok_or_else(|| laravel::abort(500))?;
            tx.query("INSERT INTO finance_charge_settlements(firm_id,charge_id,provider,provider_payment_id,kind,entry_id) VALUES($1,$2,$3,$4,'fee',$5)")
                .bind(firm_id)
                .bind(provider.charge_id)
                .bind(provider.provider)
                .bind(provider.provider_payment_id)
                .bind(fee_entry_id)
                .insert()
                .await?;
        }
    }
    if paid.checked_add(input.principal_cents) == Some(title.0) {
        tx.query(
            "UPDATE collection_outbox SET status='cancelado' WHERE firm_id=$1 AND title_id=$2 AND status='pendente'",
        )
        .bind(firm_id)
        .bind(title_id)
        .update()
        .await?;
        tx.query("UPDATE collection_reminders SET active=false WHERE firm_id=$1 AND title_id=$2 AND active=true")
            .bind(firm_id)
            .bind(title_id)
            .update()
            .await?;
        if provider.is_none() {
            crate::services::payments::cancel_title_charges_tx(tx, firm_id, title_id).await?;
        }
    }
    audit_tx(
        tx,
        AuditEvent {
            firm_id,
            user_id: input.audit_user_id,
            action: "finance.title.settled",
            subject_type: "FinanceTitle",
            subject_id: Some(title_id),
            subject_key: None,
            metadata: json!({"kind": title.2}),
        },
    )
    .await?;
    Ok(ProviderSettlementOutcome::Settled(entry_id))
}
