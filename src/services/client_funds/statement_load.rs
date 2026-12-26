use super::*;

impl Statement<'_> {
    pub(super) async fn load_receipts_tx(&self, tx: &mut Transaction<'_>) -> laravel::Result<Vec<ReceiptSnapshot>> {
        let firm_id = self.firm_id;
        let mut receipts = Vec::new();
        for receipt_id in &self.receipt_ids {
            let row = tx.query("SELECT r.id,r.contact_id,r.legal_case_id,r.account_id,r.origin,r.cleared_on::text,
                (r.gross_cents-COALESCE((SELECT sum(i.gross_cents) FROM client_fund_statement_items i
                    JOIN client_fund_statements s ON s.firm_id=i.firm_id AND s.id=i.statement_id
                    WHERE i.firm_id=r.firm_id AND i.receipt_id=r.id
                      AND NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals sr WHERE sr.firm_id=s.firm_id AND sr.statement_id=s.id)),0))::bigint AS remaining_cents
                FROM client_fund_receipts r WHERE r.firm_id=$1 AND r.id=$2 FOR UPDATE")
                .bind(firm_id).bind(receipt_id).select_one_as::<ReceiptSnapshot>().await?.ok_or_else(|| laravel::abort(404))?;
            let reversed = tx
                .query("SELECT EXISTS(SELECT 1 FROM client_fund_receipt_reversals WHERE firm_id=$1 AND receipt_id=$2)")
                .bind(firm_id)
                .bind(receipt_id)
                .scalar::<bool>()
                .await?
                .unwrap_or(false);
            if reversed {
                return Err(field_error(
                    "receipt_ids",
                    "Um recibo estornado não pode ser incluído em outra prestação.",
                ));
            }
            if row.remaining_cents <= 0 {
                return Err(field_error("receipt_ids", "Este recibo já foi totalmente repassado."));
            }
            receipts.push(row);
        }
        Ok(receipts)
    }

    /// All receipts must belong to one client and to the holding account; returns the client.
    pub(super) fn check_receipts(&self, receipts: &[ReceiptSnapshot]) -> laravel::Result<i64> {
        let contact_id = receipts[0].contact_id;
        if receipts.iter().any(|r| r.contact_id != contact_id) {
            return Err(field_error("receipt_ids", "Selecione recibos de um único cliente."));
        }
        if receipts.iter().any(|r| r.account_id != receipts[0].account_id)
            || self.input.holding_account_id != receipts[0].account_id
        {
            return Err(field_error(
                "holding_account_id",
                "Os recibos devem pertencer à mesma conta que recebeu os depósitos.",
            ));
        }
        Ok(contact_id)
    }

    /// A receivable of another person, from before the case changed its client, is not paid with this client's money.
    pub(super) async fn load_expenses_tx(
        &self,
        tx: &mut Transaction<'_>,
        contact_id: i64,
    ) -> laravel::Result<Vec<ExpenseSnapshot>> {
        let firm_id = self.firm_id;
        let mut expenses = Vec::new();
        for expense_id in &self.expense_ids {
            let row = tx.query("SELECT e.id,e.legal_case_id,l.title_id,
                case_expense_outstanding_cents(e.firm_id,e.id) AS amount_cents,
                date_trunc('month',e.incurred_on)::date::text AS competence_month,
                e.status,e.funding_state
                FROM case_expenses e JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
                LEFT JOIN case_expense_title_links l ON l.firm_id=e.firm_id AND l.expense_id=e.id AND l.active
                WHERE e.firm_id=$1 AND e.id=$2 AND lc.contact_id=$3 AND e.funding_state='adiantada_escritorio_pendente'
                  AND e.invoice_id IS NULL AND e.client_fund_statement_id IS NULL AND e.status IN ('registrada','em_reembolso') AND e.reimbursable
                  AND EXISTS(SELECT 1 FROM case_expense_receipts r WHERE r.firm_id=e.firm_id AND r.expense_id=e.id)
                  AND NOT EXISTS(SELECT 1 FROM finance_title_links tl
                    WHERE tl.firm_id=l.firm_id AND tl.title_id=l.title_id AND tl.contact_id<>$3)
                FOR UPDATE OF e")
                .bind(firm_id).bind(expense_id).bind(contact_id).select_one_as::<ExpenseSnapshot>().await?.ok_or_else(|| laravel::abort(404))?;
            if row.amount_cents <= 0 {
                return Err(field_error(
                    "expense_ids",
                    "Esta despesa já foi integralmente reembolsada.",
                ));
            }
            if let Some(title_id) = row.title_id {
                self.ensure_title_expenses_selected_tx(tx, title_id).await?;
            }
            expenses.push(row);
        }
        Ok(expenses)
    }

    /// Every expense linked to the same reimbursement title must be in the statement.
    pub(super) async fn ensure_title_expenses_selected_tx(
        &self,
        tx: &mut Transaction<'_>,
        title_id: i64,
    ) -> laravel::Result<()> {
        let linked = tx.query("SELECT expense_id FROM case_expense_title_links WHERE firm_id=$1 AND title_id=$2 AND active ORDER BY expense_id")
            .bind(self.firm_id).bind(title_id).select_as::<(i64,)>().await?;
        if linked.iter().any(|row| !self.expense_ids.contains(&row.0)) {
            return Err(field_error(
                "expense_ids",
                "Selecione todas as despesas vinculadas ao mesmo título de reembolso.",
            ));
        }
        Ok(())
    }

    /// The fee titles the retention settles; empty for a free-standing retention or no fee.
    pub(super) async fn fee_titles_tx(
        &self,
        tx: &mut Transaction<'_>,
        receipts: &[ReceiptSnapshot],
        contact_id: i64,
    ) -> laravel::Result<Vec<FeeTitleSnapshot>> {
        if self.input.fee_cents <= 0 {
            if !self.fee_title_ids.is_empty() {
                return Err(field_error(
                    "fee_title_ids",
                    "Selecione títulos somente quando houver retenção de honorários.",
                ));
            }
            return Ok(Vec::new());
        }
        let legal_case_id = receipts[0].legal_case_id;
        if receipts.iter().any(|receipt| receipt.legal_case_id != legal_case_id) {
            return Err(field_error(
                "fee_title_ids",
                "A retenção de honorários exige recibos do mesmo processo.",
            ));
        }
        if self.fee_title_ids.is_empty() {
            self.ensure_free_standing_allowed_tx(tx, contact_id, legal_case_id)
                .await?;
            return Ok(Vec::new());
        }
        let titles = self.load_fee_titles_tx(tx, contact_id, legal_case_id).await?;
        let selected_balance = titles
            .iter()
            .try_fold(0_i64, |total, title| total.checked_add(title.outstanding_cents))
            .ok_or_else(|| field_error("fee_title_ids", "O saldo dos títulos excede o limite permitido."))?;
        if self.input.fee_cents > selected_balance {
            return Err(field_error(
                "fee_cents",
                "A retenção não pode exceder o saldo aberto dos títulos selecionados.",
            ));
        }
        Ok(titles)
    }

    /// Retention without a fee title requires that no open fee title exists, and an explicit confirmation.
    pub(super) async fn ensure_free_standing_allowed_tx(
        &self,
        tx: &mut Transaction<'_>,
        contact_id: i64,
        legal_case_id: Option<i64>,
    ) -> laravel::Result<()> {
        let has_open_fee_title = tx.query("SELECT EXISTS(
            SELECT 1 FROM finance_titles t JOIN finance_title_links l ON l.firm_id=t.firm_id AND l.title_id=t.id
            WHERE t.firm_id=$1 AND l.contact_id=$2
              AND (l.legal_case_id IS NOT DISTINCT FROM $3 OR (l.legal_case_id IS NULL AND $3 IS NOT NULL AND EXISTS(
                    SELECT 1 FROM invoices i JOIN invoice_items ii ON ii.firm_id=i.firm_id AND ii.invoice_id=i.id
                    LEFT JOIN time_entries te ON te.firm_id=ii.firm_id AND te.id=ii.time_entry_id
                    LEFT JOIN case_expenses ce ON ce.firm_id=ii.firm_id AND ce.id=ii.case_expense_id
                    WHERE i.firm_id=t.firm_id AND i.receivable_title_id=t.id AND i.client_contact_id=$2 AND i.status='emitida'
                      AND (te.legal_case_id=$3 OR ce.legal_case_id=$3 OR ii.fee_case_id=$3))))
              AND t.kind='receber' AND t.status IN ('aberto','parcial')
              AND (EXISTS(SELECT 1 FROM invoices i WHERE i.firm_id=t.firm_id AND i.receivable_title_id=t.id AND i.status='emitida')
                   OR EXISTS(SELECT 1 FROM case_fee_event_titles ft WHERE ft.firm_id=t.firm_id AND ft.finance_title_id=t.id)))")
            .bind(self.firm_id).bind(contact_id).bind(legal_case_id).scalar::<bool>().await?.unwrap_or(false);
        if has_open_fee_title {
            return Err(field_error(
                "fee_title_ids",
                "Selecione os títulos de honorários em aberto para esta retenção.",
            ));
        }
        if !self.confirm_free_standing_fee_retention {
            return Err(field_error(
                "confirm_free_standing_fee_retention",
                "Confirme a retenção sem título em aberto.",
            ));
        }
        Ok(())
    }

    pub(super) async fn load_fee_titles_tx(
        &self,
        tx: &mut Transaction<'_>,
        contact_id: i64,
        legal_case_id: Option<i64>,
    ) -> laravel::Result<Vec<FeeTitleSnapshot>> {
        let mut titles = Vec::new();
        for title_id in &self.fee_title_ids {
            let title = tx.query("SELECT t.id,(t.amount_cents-COALESCE((SELECT sum(s.principal_cents) FROM finance_title_settlements s
                    WHERE s.firm_id=t.firm_id AND s.title_id=t.id AND s.reversed_by_entry_id IS NULL),0))::bigint AS outstanding_cents
                FROM finance_titles t JOIN finance_title_links l ON l.firm_id=t.firm_id AND l.title_id=t.id
                WHERE t.firm_id=$1 AND t.id=$2 AND l.contact_id=$3
                  AND (l.legal_case_id IS NOT DISTINCT FROM $4 OR (l.legal_case_id IS NULL AND $4 IS NOT NULL AND EXISTS(
                        SELECT 1 FROM invoices i JOIN invoice_items ii ON ii.firm_id=i.firm_id AND ii.invoice_id=i.id
                        LEFT JOIN time_entries te ON te.firm_id=ii.firm_id AND te.id=ii.time_entry_id
                        LEFT JOIN case_expenses ce ON ce.firm_id=ii.firm_id AND ce.id=ii.case_expense_id
                        WHERE i.firm_id=t.firm_id AND i.receivable_title_id=t.id AND i.client_contact_id=$3 AND i.status='emitida'
                          AND (te.legal_case_id=$4 OR ce.legal_case_id=$4 OR ii.fee_case_id=$4))))
                  AND t.kind='receber' AND t.status IN ('aberto','parcial')
                  AND (EXISTS(SELECT 1 FROM invoices i WHERE i.firm_id=t.firm_id AND i.receivable_title_id=t.id AND i.status='emitida')
                       OR EXISTS(SELECT 1 FROM case_fee_event_titles ft WHERE ft.firm_id=t.firm_id AND ft.finance_title_id=t.id))")
                .bind(self.firm_id).bind(title_id).bind(contact_id).bind(legal_case_id)
                .select_one_as::<FeeTitleSnapshot>().await?.ok_or_else(|| laravel::abort(404))?;
            if title.outstanding_cents <= 0 {
                return Err(field_error("fee_title_ids", "Selecione títulos com saldo em aberto."));
            }
            titles.push(title);
        }
        Ok(titles)
    }

    /// With a fee, the statement needs exactly one basis: an authorization or an agreement clause.
    pub(super) async fn check_fee_basis_tx(
        &self,
        tx: &mut Transaction<'_>,
        receipts: &[ReceiptSnapshot],
        contact_id: i64,
    ) -> laravel::Result<()> {
        if self.input.fee_cents <= 0 {
            return Ok(());
        }
        match (self.input.authorization_id, self.retention_agreement_id) {
            (Some(authorization_id), None) => {
                self.check_authorization_tx(tx, authorization_id, receipts, contact_id)
                    .await
            }
            (None, Some(agreement_id)) => self.check_agreement_tx(tx, agreement_id, receipts, contact_id).await,
            _ => Err(field_error(
                "authorization_id",
                "Registre uma autorização ou selecione um acordo com cláusula de retenção.",
            )),
        }
    }

    pub(super) async fn check_authorization_tx(
        &self,
        tx: &mut Transaction<'_>,
        authorization_id: i64,
        receipts: &[ReceiptSnapshot],
        contact_id: i64,
    ) -> laravel::Result<()> {
        let input = self.input;
        let authorization = tx.query("SELECT contact_id,legal_case_id,
                (revoked_at IS NOT NULL AND (revoked_at AT TIME ZONE 'America/Sao_Paulo')::date <= $3::date),kind,signed_on::text
            FROM fee_retention_authorizations WHERE firm_id=$1 AND id=$2 FOR SHARE")
            .bind(self.firm_id).bind(authorization_id).bind(input.transferred_on)
            .select_one_as::<(i64,Option<i64>,bool,String,Option<String>)>().await?.ok_or_else(|| laravel::abort(404))?;
        let signed_after_transfer = authorization.3 == "autorizacao_especial"
            && authorization
                .4
                .as_deref()
                .is_some_and(|signed_on| signed_on > input.transferred_on);
        let other_case = receipts
            .iter()
            .any(|r| authorization.1.is_some_and(|case_id| r.legal_case_id != Some(case_id)));
        if authorization.0 != contact_id || authorization.2 || signed_after_transfer || other_case {
            return Err(field_error(
                "authorization_id",
                "A autorização está revogada ou não corresponde ao cliente e processo.",
            ));
        }
        Ok(())
    }

    pub(super) async fn check_agreement_tx(
        &self,
        tx: &mut Transaction<'_>,
        agreement_id: i64,
        receipts: &[ReceiptSnapshot],
        contact_id: i64,
    ) -> laravel::Result<()> {
        let agreement = tx.query("SELECT a.legal_case_id,COALESCE(a.client_contact_id,lc.contact_id),a.retention_clause_encrypted IS NOT NULL
            FROM case_fee_agreements a JOIN legal_cases lc ON lc.firm_id=a.firm_id AND lc.id=a.legal_case_id
            WHERE a.firm_id=$1 AND a.id=$2 FOR SHARE OF a")
            .bind(self.firm_id).bind(agreement_id)
            .select_one_as::<(i64,Option<i64>,bool)>().await?
            .ok_or_else(|| laravel::abort(404))?;
        let mismatch = agreement.1 != Some(contact_id)
            || !agreement.2
            || receipts
                .iter()
                .any(|receipt| receipt.legal_case_id != Some(agreement.0));
        if mismatch {
            return Err(field_error(
                "case_fee_agreement_id",
                "O acordo ou os recibos não correspondem ao cliente e processo selecionados.",
            ));
        }
        self.ensure_in_force_tx(tx, (agreement.0, agreement_id)).await
    }

    /// Several fees can be in force on the day of the transfer; the clause may be of any of them.
    async fn ensure_in_force_tx(&self, tx: &mut Transaction<'_>, agreement: (i64, i64)) -> laravel::Result<()> {
        let day = self.input.transferred_on.parse().map_err(|_| laravel::abort(422))?;
        if !case_fees::is_in_force_tx(tx, self.firm_id, agreement, day).await? {
            return Err(field_error(
                "case_fee_agreement_id",
                "Este acordo não está em vigor na data do repasse. Escolha um que esteja.",
            ));
        }
        Ok(())
    }
}
