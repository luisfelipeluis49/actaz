use laravel::crypt;
use laravel::db::{self, Transaction};

use super::title_settle::{Loaded, Settle, settle_title_tx_source};
use super::*;

pub struct ProviderSettlement<'a> {
    pub provider: &'a str,
    pub provider_payment_id: &'a str,
    pub charge_id: i64,
    pub net_cents: i64,
    /// The day the client paid, when the receipt is booked later because that month is closed.
    pub paid_on: Option<&'a str>,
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
                Err(invalid_field("title_id", "Este recebimento exige conciliação manual."))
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

impl Settle<'_, '_> {
    /// Links the receipt entry to the charge and books the provider fee as a bank-fee expense.
    pub(super) async fn record_provider_rows_tx(
        &self,
        tx: &mut Transaction<'_>,
        provider: &ProviderSettlement<'_>,
        loaded: &Loaded,
        entry_id: i64,
        amount: i64,
    ) -> laravel::Result<()> {
        link_charge_settlement_tx(tx, self.firm_id, provider, "receipt", entry_id).await?;
        let fee_cents = amount - provider.net_cents;
        if fee_cents <= 0 {
            return Ok(());
        }
        let fee_entry_id = self.insert_fee_entry_tx(tx, loaded, fee_cents).await?;
        link_charge_settlement_tx(tx, self.firm_id, provider, "fee", fee_entry_id).await
    }

    pub(super) async fn insert_fee_entry_tx(
        &self,
        tx: &mut Transaction<'_>,
        loaded: &Loaded,
        fee_cents: i64,
    ) -> laravel::Result<i64> {
        let (firm_id, input) = (self.firm_id, self.input);
        let fee_category_id = tx
            .query("SELECT id FROM finance_categories WHERE firm_id=$1 AND code='tarifas_bancarias' AND nature='despesa' AND active=TRUE")
            .bind(firm_id)
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(500))?;
        // The bank keeps its fee whatever month the title belongs to.
        let booking = booking_month_tx(tx, firm_id, &loaded.title.competence_month, input.paid_on).await?;
        let fee_description = crypt::encrypt_string("Tarifa bancária — cobrança via provedor")?;
        tx.query("INSERT INTO finance_entries(firm_id,account_id,category_id,amount_cents,direction,occurred_on,competence_month,description,created_by,corrects_month) VALUES($1,$2,$3,$4,'saida',$5::date,$6::date,$7,$8,$9::date) RETURNING id")
            .bind(firm_id)
            .bind(input.account_id)
            .bind(fee_category_id)
            .bind(fee_cents)
            .bind(input.paid_on)
            .bind(&booking.month)
            .bind(fee_description)
            .bind(input.created_by)
            .bind(booking.corrects)
            .insert_returning_id()
            .await?
            .ok_or_else(|| laravel::abort(500))
    }
}

async fn link_charge_settlement_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    provider: &ProviderSettlement<'_>,
    kind: &str,
    entry_id: i64,
) -> laravel::Result<()> {
    tx.query("INSERT INTO finance_charge_settlements(firm_id,charge_id,provider,provider_payment_id,kind,entry_id,provider_paid_on) VALUES($1,$2,$3,$4,$5,$6,$7::date)")
        .bind(firm_id)
        .bind(provider.charge_id)
        .bind(provider.provider)
        .bind(provider.provider_payment_id)
        .bind(kind)
        .bind(entry_id)
        .bind(provider.paid_on)
        .insert()
        .await?;
    Ok(())
}
