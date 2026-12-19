use laravel::crypt::{self};
use laravel::db::{self, Transaction};
use serde_json::json;

use super::*;

pub async fn settle_title(firm_id: i64, title_id: i64, input: NewSettlement<'_>) -> laravel::Result<i64> {
    db::transaction(async |tx| settle_title_tx(tx, firm_id, title_id, input).await).await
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
            Err(invalid_field("title_id", "Este título não pode receber baixa."))
        }
    }
}

/// What one settlement call works on.
pub(super) struct Settle<'a, 'b> {
    pub(super) firm_id: i64,
    pub(super) title_id: i64,
    pub(super) input: &'b NewSettlement<'a>,
    pub(super) source: &'b str,
    pub(super) opposing_expense_id: Option<i64>,
    pub(super) provider: Option<&'b ProviderSettlement<'a>>,
}

pub(super) struct TitleRow {
    pub(super) amount_cents: i64,
    pub(super) status: String,
    pub(super) kind: String,
    pub(super) category_id: i64,
    pub(super) competence_month: String,
}

/// The locked rows a settlement is checked against.
pub(super) struct Loaded {
    pub(super) title: TitleRow,
    pub(super) category_nature: String,
    pub(super) category_code: String,
    pub(super) account_kind: String,
}

pub(super) fn reconcile(late_after_cancellation: bool) -> ProviderSettlementOutcome {
    ProviderSettlementOutcome::RequiresReconciliation {
        late_after_cancellation,
    }
}

pub(super) async fn settle_title_tx_source(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    title_id: i64,
    input: NewSettlement<'_>,
    source: &str,
    opposing_expense_id: Option<i64>,
    provider: Option<ProviderSettlement<'_>>,
) -> laravel::Result<ProviderSettlementOutcome> {
    let settle = Settle {
        firm_id,
        title_id,
        input: &input,
        source,
        opposing_expense_id,
        provider: provider.as_ref(),
    };
    let amount = settle.validated_amount()?;
    let encrypted = crypt::encrypt_string("Baixa de título")?;
    let loaded = settle.load_tx(tx).await?;
    if let Some(outcome) = settle.provider_gate_tx(tx).await? {
        return Ok(outcome);
    }
    if let Some(outcome) = settle.state_gate(&loaded)? {
        return Ok(outcome);
    }
    let paid = settle.paid_cents_tx(tx).await?;
    if paid
        .checked_add(input.principal_cents)
        .is_none_or(|total| total > loaded.title.amount_cents)
    {
        return settle.excess_outcome();
    }
    let entry_id = settle.post_tx(tx, &loaded, amount, &encrypted).await?;
    if paid.checked_add(input.principal_cents) == Some(loaded.title.amount_cents) {
        settle.close_collection_tx(tx).await?;
    }
    settle.audit_settled_tx(tx, &loaded).await?;
    Ok(ProviderSettlementOutcome::Settled(entry_id))
}

impl Settle<'_, '_> {
    /// The net amount booked: principal plus interest minus discount; provider fees must fit in it.
    fn validated_amount(&self) -> laravel::Result<i64> {
        let input = self.input;
        if input.principal_cents <= 0 || input.acrescimo_cents < 0 || input.desconto_cents < 0 {
            return Err(invalid_field(
                "principal_brl",
                "Informe valores positivos ou zero para acréscimos e descontos.",
            ));
        }
        let Some(amount) = input
            .principal_cents
            .checked_add(input.acrescimo_cents)
            .and_then(|value| value.checked_sub(input.desconto_cents))
            .filter(|value| *value > 0)
        else {
            return Err(invalid_field(
                "principal_brl",
                "O valor líquido da baixa deve ser maior que zero.",
            ));
        };
        if self
            .provider
            .is_some_and(|provider| provider.net_cents < 0 || provider.net_cents > amount)
        {
            return Err(invalid_field(
                "principal_brl",
                "O valor líquido informado pelo provedor é inválido.",
            ));
        }
        Ok(amount)
    }

    /// Locks the firm and the title, and loads the category and account the settlement posts to.
    async fn load_tx(&self, tx: &mut Transaction<'_>) -> laravel::Result<Loaded> {
        let (firm_id, title_id) = (self.firm_id, self.title_id);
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
            .bind(self.input.account_id)
            .select_one_as::<(String, bool)>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        if !account.1 || !category.2 {
            return Err(invalid_field("account_id", "Selecione uma conta e categoria ativas."));
        }
        let title = self.lock_title_tx(tx).await?;
        Ok(Loaded {
            title,
            category_nature: category.0,
            category_code: category.1,
            account_kind: account.0,
        })
    }

    async fn lock_title_tx(&self, tx: &mut Transaction<'_>) -> laravel::Result<TitleRow> {
        let (firm_id, title_id) = (self.firm_id, self.title_id);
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
        if sucumbencia_title && self.input.desconto_cents > 0 {
            return Err(invalid_field(
                "desconto_brl",
                "Não aplique descontos em honorários de sucumbência; os valores recíprocos devem permanecer independentes.",
            ));
        }
        Ok(TitleRow {
            amount_cents: title.0,
            status: title.1,
            kind: title.2,
            category_id: title.3,
            competence_month: title.4,
        })
    }

    /// For provider receipts: a payment already booked is returned as is; a charge in a state that cannot
    /// take the money goes to manual reconciliation.
    async fn provider_gate_tx(&self, tx: &mut Transaction<'_>) -> laravel::Result<Option<ProviderSettlementOutcome>> {
        let Some(provider) = self.provider else {
            return Ok(None);
        };
        let (firm_id, title_id) = (self.firm_id, self.title_id);
        let charge_status = tx
            .query("SELECT status FROM finance_charges WHERE firm_id=$1 AND id=$2 AND title_id=$3 FOR UPDATE")
            .bind(firm_id)
            .bind(provider.charge_id)
            .bind(title_id)
            .scalar::<String>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let booked = tx
            .query("SELECT entry_id FROM finance_charge_settlements WHERE firm_id=$1 AND provider=$2 AND provider_payment_id=$3 AND kind='receipt'")
            .bind(firm_id)
            .bind(provider.provider)
            .bind(provider.provider_payment_id)
            .scalar::<i64>()
            .await?;
        if let Some(entry_id) = booked {
            return Ok(Some(ProviderSettlementOutcome::Settled(entry_id)));
        }
        let status = charge_status.as_str();
        if matches!(status, "cancelado" | "cancelamento_pendente" | "pago_apos_cancelamento") {
            return Ok(Some(reconcile(true)));
        }
        if matches!(
            status,
            "recebido" | "pago_simulado" | "refundado" | "requer_conciliacao"
        ) {
            return Ok(Some(reconcile(false)));
        }
        Ok(None)
    }

    /// The title must be able to take a settlement; provider receipts need an open receivable and a bank account.
    fn state_gate(&self, loaded: &Loaded) -> laravel::Result<Option<ProviderSettlementOutcome>> {
        let title = &loaded.title;
        let nature_matches = expected_title_nature(&title.kind, &loaded.category_code)
            .is_some_and(|expected| loaded.category_nature == expected);
        if title.status == "cancelado" || !nature_matches {
            return Err(invalid_field("title_id", "Este título não pode receber baixa."));
        }
        if self.provider.is_none() {
            return Ok(None);
        }
        if title.kind != "receber" || !matches!(title.status.as_str(), "aberto" | "parcial") {
            return Ok(Some(reconcile(false)));
        }
        if loaded.account_kind != "banco" {
            return Err(invalid_field("account_id", "Selecione uma conta bancária ativa."));
        }
        Ok(None)
    }

    async fn paid_cents_tx(&self, tx: &mut Transaction<'_>) -> laravel::Result<i64> {
        let paid = tx
            .query("SELECT COALESCE(sum(principal_cents),0)::bigint FROM finance_title_settlements WHERE firm_id=$1 AND title_id=$2 AND reversed_by_entry_id IS NULL")
            .bind(self.firm_id)
            .bind(self.title_id)
            .scalar::<i64>()
            .await?;
        Ok(paid.unwrap_or(0))
    }

    /// A settlement above the open balance: reconcile provider receipts, reject manual ones.
    fn excess_outcome(&self) -> laravel::Result<ProviderSettlementOutcome> {
        if self.provider.is_some() {
            return Ok(reconcile(false));
        }
        Err(invalid_field("principal_brl", "A baixa excede o saldo do título."))
    }

    /// Books the entry and settlement, and for provider receipts the charge link and bank fee.
    async fn post_tx(
        &self,
        tx: &mut Transaction<'_>,
        loaded: &Loaded,
        amount: i64,
        encrypted: &str,
    ) -> laravel::Result<i64> {
        let entry_id = self.insert_entry_tx(tx, loaded, amount, encrypted).await?;
        self.insert_settlement_tx(tx, entry_id).await?;
        if let Some(provider) = self.provider {
            self.record_provider_rows_tx(tx, provider, loaded, entry_id, amount)
                .await?;
        }
        Ok(entry_id)
    }

    async fn audit_settled_tx(&self, tx: &mut Transaction<'_>, loaded: &Loaded) -> laravel::Result<()> {
        let event = AuditEvent {
            firm_id: self.firm_id,
            user_id: self.input.audit_user_id,
            action: "finance.title.settled",
            subject_type: "FinanceTitle",
            subject_id: Some(self.title_id),
            subject_key: None,
            metadata: json!({"kind": loaded.title.kind}),
        };
        audit_tx(tx, event).await
    }

    /// Posts the ledger entry (and its contact/case link) for the settlement.
    async fn insert_entry_tx(
        &self,
        tx: &mut Transaction<'_>,
        loaded: &Loaded,
        amount: i64,
        encrypted: &str,
    ) -> laravel::Result<i64> {
        let (firm_id, title_id, input) = (self.firm_id, self.title_id, self.input);
        let link = tx
            .query("SELECT contact_id,legal_case_id FROM finance_title_links WHERE firm_id=$1 AND title_id=$2")
            .bind(firm_id)
            .bind(title_id)
            .select_one_as::<(Option<i64>, Option<i64>)>()
            .await?;
        let direction = if loaded.title.kind == "pagar" {
            "saida"
        } else {
            "entrada"
        };
        let entry_id = tx
            .query("INSERT INTO finance_entries (firm_id,account_id,category_id,amount_cents,direction,occurred_on,competence_month,description,created_by) VALUES ($1,$2,$3,$4,$5,$6::date,$7::date,$8,$9) RETURNING id")
            .bind(firm_id)
            .bind(input.account_id)
            .bind(loaded.title.category_id)
            .bind(amount)
            .bind(direction)
            .bind(input.paid_on)
            .bind(&loaded.title.competence_month)
            .bind(encrypted)
            .bind(input.created_by)
            .insert_returning_id()
            .await?
            .ok_or_else(|| laravel::abort(500))?;
        if let Some((contact_id, legal_case_id)) = link {
            insert_entry_link_tx(tx, firm_id, entry_id, contact_id, legal_case_id).await?;
        }
        Ok(entry_id)
    }

    /// Records the settlement row and lets expenses and fee events follow the title.
    async fn insert_settlement_tx(&self, tx: &mut Transaction<'_>, entry_id: i64) -> laravel::Result<()> {
        let (firm_id, title_id, input) = (self.firm_id, self.title_id, self.input);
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
        let (source, expense_id) = (self.source, self.opposing_expense_id);
        let principal = input.principal_cents;
        crate::services::case_expenses::allocate_settlement_tx(
            tx,
            firm_id,
            title_id,
            settlement_id,
            principal,
            source,
            expense_id,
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
        .await
    }

    /// A fully paid title stops its collection reminders and open provider charges.
    async fn close_collection_tx(&self, tx: &mut Transaction<'_>) -> laravel::Result<()> {
        let (firm_id, title_id) = (self.firm_id, self.title_id);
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
        if self.provider.is_none() {
            crate::services::payments::cancel_title_charges_tx(tx, firm_id, title_id).await?;
        }
        Ok(())
    }
}

async fn insert_entry_link_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    entry_id: i64,
    contact_id: Option<i64>,
    legal_case_id: Option<i64>,
) -> laravel::Result<()> {
    tx.query("INSERT INTO finance_entry_links(firm_id,entry_id,contact_id,legal_case_id) VALUES($1,$2,$3,$4)")
        .bind(firm_id)
        .bind(entry_id)
        .bind(contact_id)
        .bind(legal_case_id)
        .insert()
        .await?;
    Ok(())
}
