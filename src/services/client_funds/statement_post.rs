use super::statement_tx::{Posting, Totals};
use super::*;

/// How much of a receipt goes to fees, expenses, tax and back to the client.
pub(super) struct ReceiptSplit {
    gross: i64,
    fee: i64,
    expense: i64,
    tax: i64,
    net: i64,
}

/// An entry the statement posts to the ledger.
pub(super) struct StatementEntry<'a> {
    account_id: i64,
    category_id: i64,
    amount_cents: i64,
    direction: &'a str,
    competence_month: &'a str,
    description: &'a str,
    legal_case_id: Option<i64>,
}

/// The ledger entries one receipt's item points to.
struct ItemEntries {
    payout: Option<i64>,
    fee: Option<i64>,
    expense: Option<i64>,
    tax: Option<i64>,
}

impl Statement<'_> {
    pub(super) async fn post_entry_tx(
        &self,
        tx: &mut Transaction<'_>,
        posting: &Posting,
        entry: StatementEntry<'_>,
    ) -> laravel::Result<i64> {
        let input = self.input;
        let new_entry = finance::NewEntry {
            account_id: entry.account_id,
            category_id: entry.category_id,
            amount_cents: entry.amount_cents,
            direction: entry.direction,
            occurred_on: input.transferred_on,
            competence_month: entry.competence_month,
            description: entry.description,
            contact_id: Some(posting.contact_id),
            legal_case_id: entry.legal_case_id,
            created_by: input.created_by,
            audit_user_id: input.audit_user_id,
        };
        finance::create_entry_tx(tx, self.firm_id, new_entry).await
    }

    /// Retained fees without a title become a fee entry of their own.
    pub(super) async fn free_standing_fee_entry_tx(
        &self,
        tx: &mut Transaction<'_>,
        posting: &Posting,
        no_fee_titles: bool,
    ) -> laravel::Result<Option<i64>> {
        let input = self.input;
        if input.fee_cents <= 0 || !no_fee_titles {
            return Ok(None);
        }
        let entry = StatementEntry {
            account_id: input.firm_account_id,
            category_id: posting.categories.fees,
            amount_cents: input.fee_cents,
            direction: "entrada",
            competence_month: &posting.competence,
            description: "Honorários retidos conforme prestação de contas",
            legal_case_id: None,
        };
        self.post_entry_tx(tx, posting, entry).await.map(Some)
    }

    /// (title, amount, expense) settlements: fee titles in order until the retention is used, then expense titles.
    pub(super) fn settlement_plan(
        &self,
        fee_titles: &[FeeTitleSnapshot],
        expenses: &[ExpenseSnapshot],
    ) -> Vec<(i64, i64, Option<i64>)> {
        let mut plan = Vec::new();
        let mut fee_cents_left = self.input.fee_cents;
        for title in fee_titles {
            if fee_cents_left == 0 {
                break;
            }
            let amount = title.outstanding_cents.min(fee_cents_left);
            plan.push((title.id, amount, None));
            fee_cents_left -= amount;
        }
        for expense in expenses {
            if let Some(title_id) = expense.title_id {
                plan.push((title_id, expense.amount_cents, Some(expense.id)));
            }
        }
        plan.sort_by_key(|(title_id, _, expense_id)| (*title_id, expense_id.unwrap_or_default()));
        plan
    }

    /// Settles the planned titles; returns the (expense, amount, entry) rows for expense titles.
    pub(super) async fn settle_titles_tx(
        &self,
        tx: &mut Transaction<'_>,
        statement_id: i64,
        fee_titles: &[FeeTitleSnapshot],
        expenses: &[ExpenseSnapshot],
    ) -> laravel::Result<Vec<(i64, i64, i64)>> {
        let (firm_id, input) = (self.firm_id, self.input);
        let mut expense_entries = Vec::new();
        for (title_id, amount, expense_id) in self.settlement_plan(fee_titles, expenses) {
            // Statement retention may only partially settle an invoice-backed title. Queue any
            // provider charge cancellation in this transaction so a late payment is reconciled.
            crate::services::payments::cancel_title_charges_tx(tx, firm_id, title_id).await?;
            let settlement = finance::NewSettlement {
                account_id: input.firm_account_id,
                principal_cents: amount,
                acrescimo_cents: 0,
                desconto_cents: 0,
                paid_on: input.transferred_on,
                created_by: input.created_by,
                audit_user_id: input.audit_user_id,
            };
            let entry_id = finance::settle_title_tx(tx, firm_id, title_id, settlement).await?;
            match expense_id {
                Some(expense_id) => expense_entries.push((expense_id, amount, entry_id)),
                None => {
                    self.link_fee_settlement_tx(tx, statement_id, title_id, entry_id, amount)
                        .await?
                }
            }
        }
        Ok(expense_entries)
    }

    pub(super) async fn link_fee_settlement_tx(
        &self,
        tx: &mut Transaction<'_>,
        statement_id: i64,
        title_id: i64,
        entry_id: i64,
        amount: i64,
    ) -> laravel::Result<()> {
        let firm_id = self.firm_id;
        let settlement_id = tx
            .query("SELECT id FROM finance_title_settlements WHERE firm_id=$1 AND entry_id=$2")
            .bind(firm_id)
            .bind(entry_id)
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(500))?;
        tx.query("INSERT INTO client_fund_statement_fee_settlements(firm_id,statement_id,title_id,settlement_id,amount_cents) VALUES($1,$2,$3,$4,$5)")
            .bind(firm_id).bind(statement_id).bind(title_id).bind(settlement_id).bind(amount).insert().await?;
        Ok(())
    }

    /// Expenses without a reimbursement title are reimbursed by a ledger entry of their own.
    pub(super) async fn reimburse_untitled_expenses_tx(
        &self,
        tx: &mut Transaction<'_>,
        posting: &Posting,
        expenses: &[ExpenseSnapshot],
        expense_entries: &mut Vec<(i64, i64, i64)>,
    ) -> laravel::Result<()> {
        for expense in expenses.iter().filter(|expense| expense.title_id.is_none()) {
            let entry = StatementEntry {
                account_id: self.input.firm_account_id,
                category_id: posting.categories.reimbursements,
                amount_cents: expense.amount_cents,
                direction: "entrada",
                competence_month: &expense.competence_month,
                description: "Reembolso de despesa retido em prestação de contas",
                legal_case_id: Some(expense.legal_case_id),
            };
            let entry_id = self.post_entry_tx(tx, posting, entry).await?;
            case_expenses::settle_client_fund_expense_tx(tx, self.firm_id, expense.id).await?;
            expense_entries.push((expense.id, expense.amount_cents, entry_id));
        }
        Ok(())
    }

    /// A liability ledger entry (outflow from the holding account); `None` when there is nothing to post.
    async fn liability_entry_tx(
        &self,
        tx: &mut Transaction<'_>,
        posting: &Posting,
        receipt: &ReceiptSnapshot,
        (amount_cents, description): (i64, &str),
    ) -> laravel::Result<Option<i64>> {
        if amount_cents <= 0 {
            return Ok(None);
        }
        let entry = StatementEntry {
            account_id: receipt.account_id,
            category_id: posting.categories.liability,
            amount_cents,
            direction: "saida",
            competence_month: &posting.competence,
            description,
            legal_case_id: None,
        };
        self.post_entry_tx(tx, posting, entry).await.map(Some)
    }

    /// The payout, fee, expense and tax liability entries of one receipt, in that order.
    async fn liability_entries_tx(
        &self,
        tx: &mut Transaction<'_>,
        posting: &Posting,
        receipt: &ReceiptSnapshot,
        split: &ReceiptSplit,
    ) -> laravel::Result<ItemEntries> {
        let payout = self
            .liability_entry_tx(tx, posting, receipt, (split.net, "Repasse de valores ao cliente"))
            .await?;
        let fee = self
            .liability_entry_tx(tx, posting, receipt, (split.fee, "Retenção autorizada de honorários"))
            .await?;
        let expense = self
            .liability_entry_tx(
                tx,
                posting,
                receipt,
                (split.expense, "Retenção de reembolso de despesas"),
            )
            .await?;
        let tax = self
            .liability_entry_tx(
                tx,
                posting,
                receipt,
                (split.tax, "Tributo retido na prestação de contas"),
            )
            .await?;
        Ok(ItemEntries {
            payout,
            fee,
            expense,
            tax,
        })
    }

    /// One statement item per receipt: how much went to fees, expenses, tax and the client.
    pub(super) async fn insert_items_tx(
        &self,
        tx: &mut Transaction<'_>,
        statement_id: i64,
        posting: &Posting,
        receipts: &[ReceiptSnapshot],
        totals: &Totals,
        fee_entry_id: Option<i64>,
    ) -> laravel::Result<()> {
        let input = self.input;
        let mut left = (input.fee_cents, totals.expenses_cents, input.tax_cents);
        for receipt in receipts {
            let split = split_receipt(receipt.remaining_cents, &mut left);
            let entries = self.liability_entries_tx(tx, posting, receipt, &split).await?;
            self.insert_item_row_tx(tx, statement_id, receipt, &split, (fee_entry_id, &entries))
                .await?;
        }
        Ok(())
    }

    async fn insert_item_row_tx(
        &self,
        tx: &mut Transaction<'_>,
        statement_id: i64,
        receipt: &ReceiptSnapshot,
        split: &ReceiptSplit,
        (fee_entry_id, entries): (Option<i64>, &ItemEntries),
    ) -> laravel::Result<()> {
        let (authorization_id, agreement_id) = self.fee_basis_ids();
        tx.query("INSERT INTO client_fund_statement_items(firm_id,statement_id,receipt_id,legal_case_id,origin,cleared_on,gross_cents,fee_cents,expense_cents,tax_cents,net_cents,authorization_id,case_fee_agreement_id,fee_entry_id,payout_entry_id,fee_liability_entry_id,expense_liability_entry_id,tax_liability_entry_id)
            VALUES($1,$2,$3,$4,$5,$6::date,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18)")
            .bind(self.firm_id).bind(statement_id).bind(receipt.id).bind(receipt.legal_case_id).bind(&receipt.origin).bind(&receipt.cleared_on).bind(split.gross).bind(split.fee).bind(split.expense).bind(split.tax).bind(split.net)
            .bind(authorization_id).bind(agreement_id).bind(fee_entry_id).bind(entries.payout).bind(entries.fee).bind(entries.expense).bind(entries.tax).insert().await?;
        Ok(())
    }

    pub(super) async fn insert_expense_rows_tx(
        &self,
        tx: &mut Transaction<'_>,
        statement_id: i64,
        expenses: &[ExpenseSnapshot],
        expense_entries: &[(i64, i64, i64)],
    ) -> laravel::Result<()> {
        for (expense_id, amount, entry_id) in expense_entries {
            let expense = expenses
                .iter()
                .find(|expense| expense.id == *expense_id)
                .ok_or_else(|| laravel::abort(500))?;
            tx.query("INSERT INTO client_fund_statement_expenses(firm_id,statement_id,expense_id,entry_id,amount_cents,previous_status,previous_funding_state)
                VALUES($1,$2,$3,$4,$5,$6,$7)")
                .bind(self.firm_id).bind(statement_id).bind(expense_id).bind(entry_id).bind(amount)
                .bind(&expense.status).bind(&expense.funding_state).insert().await?;
        }
        Ok(())
    }

    /// Bank details are deleted once the client has no balance left in the holding account.
    pub(super) async fn clear_bank_details_if_empty_tx(
        &self,
        tx: &mut Transaction<'_>,
        contact_id: i64,
    ) -> laravel::Result<()> {
        let firm_id = self.firm_id;
        let remaining = tx.query("SELECT COALESCE(sum(r.gross_cents),0)-COALESCE(sum(x.used_cents),0) FROM client_fund_receipts r LEFT JOIN LATERAL (SELECT sum(i.gross_cents) used_cents FROM client_fund_statement_items i JOIN client_fund_statements s ON s.firm_id=i.firm_id AND s.id=i.statement_id WHERE i.firm_id=r.firm_id AND i.receipt_id=r.id AND NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals sr WHERE sr.firm_id=s.firm_id AND sr.statement_id=s.id)) x ON TRUE WHERE r.firm_id=$1 AND r.contact_id=$2 AND NOT EXISTS(SELECT 1 FROM client_fund_receipt_reversals rr WHERE rr.firm_id=r.firm_id AND rr.receipt_id=r.id)")
            .bind(firm_id).bind(contact_id).scalar::<i64>().await?.unwrap_or(0);
        if remaining == 0 {
            tx.query("DELETE FROM client_fund_bank_details WHERE firm_id=$1 AND contact_id=$2")
                .bind(firm_id)
                .bind(contact_id)
                .delete()
                .await?;
        }
        Ok(())
    }
}

/// Fees, then expenses, then tax are taken from each receipt in turn until each total is used up.
fn split_receipt(gross: i64, left: &mut (i64, i64, i64)) -> ReceiptSplit {
    let fee = gross.min(left.0);
    left.0 -= fee;
    let expense = gross.saturating_sub(fee).min(left.1);
    left.1 -= expense;
    let tax = gross.saturating_sub(fee).saturating_sub(expense).min(left.2);
    left.2 -= tax;
    ReceiptSplit {
        gross,
        fee,
        expense,
        tax,
        net: gross - fee - expense - tax,
    }
}
