use super::*;

/// A validated statement request: ids are sorted and unique, text fields are encrypted.
pub(super) struct Statement<'a> {
    pub(super) firm_id: i64,
    pub(super) input: &'a NewStatement<'a>,
    pub(super) retention_agreement_id: Option<i64>,
    pub(super) confirm_free_standing_fee_retention: bool,
    pub(super) receipt_ids: Vec<i64>,
    pub(super) expense_ids: Vec<i64>,
    pub(super) fee_title_ids: Vec<i64>,
    pub(super) proof_reference: String,
    pub(super) tax_description: Option<String>,
}

pub(super) struct Totals {
    pub(super) gross_cents: i64,
    pub(super) expenses_cents: i64,
    pub(super) net_cents: i64,
}

/// Who the ledger entries are for and where they land.
pub(super) struct Posting {
    pub(super) contact_id: i64,
    pub(super) categories: Categories,
    pub(super) competence: String,
}

pub(super) struct Categories {
    pub(super) liability: i64,
    pub(super) fees: i64,
    pub(super) reimbursements: i64,
}

impl Statement<'_> {
    pub(super) async fn create_tx(&self, tx: &mut Transaction<'_>) -> laravel::Result<i64> {
        let (firm_id, input) = (self.firm_id, self.input);
        lock_firm(tx, firm_id).await?;
        let date = ("transferred_on", input.transferred_on);
        finance::ensure_open_for_client_money_tx(tx, firm_id, date, "na referência do comprovante").await?;
        let receipts = self.load_receipts_tx(tx).await?;
        let contact_id = self.check_receipts(&receipts)?;
        let expenses = self.load_expenses_tx(tx, contact_id).await?;
        let totals = self.totals(&receipts, &expenses)?;
        let fee_titles = self.fee_titles_tx(tx, &receipts, contact_id).await?;
        self.check_fee_basis_tx(tx, &receipts, contact_id).await?;
        let fee_answer = self.fee_answer_tx(tx, &receipts, fee_titles.is_empty()).await?;
        let year = self.statement_year()?;
        let categories = categories_tx(tx, firm_id).await?;
        self.ensure_accounts_active_tx(tx).await?;
        let statement_id = self.insert_statement_tx(tx, contact_id, year, &totals).await?;
        self.store_answer_tx(tx, statement_id, fee_answer).await?;
        let competence = format!("{}-01", &input.transferred_on[..7]);
        let posting = Posting {
            contact_id,
            categories,
            competence,
        };
        let fee_entry_id = self
            .free_standing_fee_entry_tx(tx, &posting, fee_titles.is_empty())
            .await?;
        let mut expense_entries = self.settle_titles_tx(tx, statement_id, &fee_titles, &expenses).await?;
        self.reimburse_untitled_expenses_tx(tx, &posting, &expenses, &mut expense_entries)
            .await?;
        self.insert_items_tx(tx, statement_id, &posting, &receipts, &totals, fee_entry_id)
            .await?;
        self.insert_expense_rows_tx(tx, statement_id, &expenses, &expense_entries)
            .await?;
        self.clear_bank_details_if_empty_tx(tx, contact_id).await?;
        self.audit_created_tx(tx, statement_id).await?;
        Ok(statement_id)
    }

    fn statement_year(&self) -> laravel::Result<i16> {
        self.input.transferred_on[..4]
            .parse()
            .map_err(|_| field_error("transferred_on", "Informe uma data válida."))
    }

    async fn audit_created_tx(&self, tx: &mut Transaction<'_>, statement_id: i64) -> laravel::Result<()> {
        let action = "finance.client_fund.statement.created";
        let metadata = self.audit_metadata();
        audit(
            tx,
            self.firm_id,
            self.input.audit_user_id,
            action,
            "ClientFundStatement",
            statement_id,
            metadata,
        )
        .await
    }

    pub(super) fn totals(&self, receipts: &[ReceiptSnapshot], expenses: &[ExpenseSnapshot]) -> laravel::Result<Totals> {
        let input = self.input;
        let gross_cents = receipts
            .iter()
            .try_fold(0_i64, |total, r| total.checked_add(r.remaining_cents))
            .ok_or_else(|| field_error("receipt_ids", "O saldo excede o limite permitido."))?;
        let expenses_cents = expenses
            .iter()
            .try_fold(0_i64, |total, e| total.checked_add(e.amount_cents))
            .ok_or_else(|| field_error("expense_ids", "O total excede o limite permitido."))?;
        let net_cents = gross_cents
            .checked_sub(input.fee_cents)
            .and_then(|n| n.checked_sub(expenses_cents))
            .and_then(|n| n.checked_sub(input.tax_cents))
            .filter(|n| *n >= 0)
            .ok_or_else(|| field_error("net_cents", "O valor líquido não pode ser negativo."))?;
        Ok(Totals {
            gross_cents,
            expenses_cents,
            net_cents,
        })
    }

    /// The (authorization, agreement) the statement items record as the fee basis.
    pub(super) fn fee_basis_ids(&self) -> (Option<i64>, Option<i64>) {
        let has_fee = self.input.fee_cents > 0;
        let authorization = if has_fee && self.retention_agreement_id.is_some() {
            None
        } else {
            self.input.authorization_id
        };
        let agreement = if has_fee { self.retention_agreement_id } else { None };
        (authorization, agreement)
    }

    pub(super) async fn ensure_accounts_active_tx(&self, tx: &mut Transaction<'_>) -> laravel::Result<()> {
        let input = self.input;
        let mut account_ids = vec![
            input.holding_account_id,
            input.firm_account_id,
            input.destination_account_id,
        ];
        account_ids.sort_unstable();
        account_ids.dedup();
        for account_id in &account_ids {
            let active = tx
                .query("SELECT active FROM finance_accounts WHERE firm_id=$1 AND id=$2 FOR SHARE")
                .bind(self.firm_id)
                .bind(account_id)
                .scalar::<bool>()
                .await?
                .ok_or_else(|| laravel::abort(404))?;
            if !active {
                return Err(field_error("account_id", "Selecione contas financeiras ativas."));
            }
        }
        Ok(())
    }

    /// Takes the next statement number of the year and inserts the statement.
    pub(super) async fn insert_statement_tx(
        &self,
        tx: &mut Transaction<'_>,
        contact_id: i64,
        year: i16,
        totals: &Totals,
    ) -> laravel::Result<i64> {
        let (firm_id, input) = (self.firm_id, self.input);
        tx.query("INSERT INTO client_fund_statement_counters(firm_id,year,next_number) VALUES($1,$2,1) ON CONFLICT(firm_id,year) DO NOTHING").bind(firm_id).bind(year).insert().await?;
        let number = tx
            .query("SELECT next_number FROM client_fund_statement_counters WHERE firm_id=$1 AND year=$2 FOR UPDATE")
            .bind(firm_id)
            .bind(year)
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(500))?;
        tx.query("UPDATE client_fund_statement_counters SET next_number=next_number+1 WHERE firm_id=$1 AND year=$2")
            .bind(firm_id)
            .bind(year)
            .update()
            .await?;
        tx.query("INSERT INTO client_fund_statements(firm_id,contact_id,year,number,gross_cents,fees_cents,expenses_cents,tax_cents,net_cents,holding_account_id,destination_account_id,transferred_on,proof_reference_encrypted,tax_description_encrypted,created_by)
            VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12::date,$13,$14,$15) RETURNING id")
            .bind(firm_id).bind(contact_id).bind(year).bind(number).bind(totals.gross_cents).bind(input.fee_cents).bind(totals.expenses_cents).bind(input.tax_cents).bind(totals.net_cents)
            .bind(input.holding_account_id).bind(input.destination_account_id).bind(input.transferred_on).bind(self.proof_reference.as_str()).bind(self.tax_description.as_deref()).bind(input.created_by)
            .insert_returning_id().await?.ok_or_else(|| laravel::abort(500))
    }

    pub(super) fn audit_metadata(&self) -> serde_json::Value {
        let (receipt_ids, expense_ids) = (&self.receipt_ids, &self.expense_ids);
        match self.fee_basis_ids().1 {
            Some(agreement_id) => {
                json!({"kind":"prestacao_contas","receipt_ids":receipt_ids,"expense_ids":expense_ids,"fee_basis_kind":"case_fee_agreement","case_fee_agreement_id":agreement_id})
            }
            None => json!({"kind":"prestacao_contas","receipt_ids":receipt_ids,"expense_ids":expense_ids}),
        }
    }
}

pub(super) async fn categories_tx(tx: &mut Transaction<'_>, firm_id: i64) -> laravel::Result<Categories> {
    let rows = tx.query("SELECT id,code FROM finance_categories WHERE firm_id=$1 AND code IN ('valores_terceiros','honorarios_contratuais','reembolso_despesas') AND active ORDER BY id FOR SHARE")
        .bind(firm_id).select_as::<(i64,String)>().await?;
    let find = |code: &str| category(&rows, code).ok_or_else(|| laravel::abort(404));
    Ok(Categories {
        liability: find("valores_terceiros")?,
        fees: find("honorarios_contratuais")?,
        reimbursements: find("reembolso_despesas")?,
    })
}
