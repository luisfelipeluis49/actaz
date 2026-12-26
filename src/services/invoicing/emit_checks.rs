//! What must be true of a draft before it is issued.
use laravel::db::Transaction;

use super::emit::Emission;
use super::fees::ensure_fees_hold_tx;
use super::{case_visible_to_tx, field_error};

impl Emission {
    /// The issuer must be able to see every case the invoice bills.
    pub(super) async fn ensure_visible_tx(&self, tx: &mut Transaction<'_>) -> laravel::Result<()> {
        let (firm_id, invoice_id) = (self.firm_id, self.invoice_id);
        let case_ids = tx.query("SELECT te.legal_case_id FROM invoice_items ii JOIN time_entries te ON te.firm_id=ii.firm_id AND te.id=ii.time_entry_id
                    WHERE ii.firm_id=$1 AND ii.invoice_id=$2 AND ii.kind='tempo'
                UNION SELECT e.legal_case_id FROM invoice_items ii JOIN case_expenses e ON e.firm_id=ii.firm_id AND e.id=ii.case_expense_id
                    WHERE ii.firm_id=$1 AND ii.invoice_id=$2 AND ii.kind='despesa'
                UNION SELECT fee_case_id FROM invoice_items WHERE firm_id=$1 AND invoice_id=$2 AND kind='honorario' ORDER BY 1")
                .bind(firm_id).bind(invoice_id).select_as::<(i64,)>().await?;
        for (case_id,) in case_ids {
            if !case_visible_to_tx(tx, firm_id, self.created_by, case_id).await? {
                return Err(laravel::abort(404));
            }
        }
        Ok(())
    }

    /// Expenses need receipts and an unchanged amount, agreed fees an unchanged agreement; everything must still be
    /// reserved for this client.
    pub(super) async fn ensure_emittable_tx(&self, tx: &mut Transaction<'_>) -> laravel::Result<()> {
        let (firm_id, invoice_id) = (self.firm_id, self.invoice_id);
        let missing_receipt = tx.query("SELECT EXISTS(SELECT 1 FROM invoice_items ii JOIN case_expenses e ON e.firm_id=ii.firm_id AND e.id=ii.case_expense_id
                WHERE ii.firm_id=$1 AND ii.invoice_id=$2 AND ii.kind='despesa' AND NOT EXISTS(
                    SELECT 1 FROM case_expense_receipts r WHERE r.firm_id=e.firm_id AND r.expense_id=e.id))")
                .bind(firm_id).bind(invoice_id).scalar::<bool>().await?.unwrap_or(true);
        if missing_receipt {
            return Err(field_error(
                "expense_ids",
                "Cada despesa reembolsável precisa de ao menos um comprovante.",
            ));
        }
        let changed_expense_amount = tx
            .query(
                "SELECT EXISTS(SELECT 1 FROM invoice_items ii
                JOIN case_expenses e ON e.firm_id=ii.firm_id AND e.id=ii.case_expense_id
                WHERE ii.firm_id=$1 AND ii.invoice_id=$2 AND ii.kind='despesa'
                  AND ii.amount_cents <> case_expense_outstanding_cents(e.firm_id,e.id))",
            )
            .bind(firm_id)
            .bind(invoice_id)
            .scalar::<bool>()
            .await?
            .unwrap_or(true);
        if changed_expense_amount {
            return Err(field_error(
                "expense_ids",
                "O valor a reembolsar da despesa mudou; atualize o rascunho",
            ));
        }
        ensure_fees_hold_tx(tx, (firm_id, invoice_id, self.client_contact_id)).await?;
        self.ensure_reservations_tx(tx).await
    }

    async fn ensure_reservations_tx(&self, tx: &mut Transaction<'_>) -> laravel::Result<()> {
        let (firm_id, invoice_id) = (self.firm_id, self.invoice_id);
        let reservation_mismatch=tx.query("SELECT EXISTS(SELECT 1 FROM invoice_items ii
                JOIN time_entries te ON te.firm_id=ii.firm_id AND te.id=ii.time_entry_id
                JOIN legal_cases lc ON lc.firm_id=te.firm_id AND lc.id=te.legal_case_id
                WHERE ii.firm_id=$1 AND ii.invoice_id=$2 AND ii.reservation_active
                  AND (te.status<>'aprovado' OR NOT te.billable OR te.invoice_id IS DISTINCT FROM ii.invoice_id OR lc.contact_id IS DISTINCT FROM $3))")
                .bind(firm_id).bind(invoice_id).bind(self.client_contact_id).scalar::<bool>().await?.unwrap_or(true);
        if reservation_mismatch {
            return Err(laravel::abort(404));
        }
        let expense_reservation_mismatch = tx.query("SELECT EXISTS(SELECT 1 FROM invoice_items ii
                JOIN case_expenses e ON e.firm_id=ii.firm_id AND e.id=ii.case_expense_id
                JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
                WHERE ii.firm_id=$1 AND ii.invoice_id=$2 AND ii.kind='despesa'
                  AND (e.invoice_id IS DISTINCT FROM ii.invoice_id OR e.status<>'registrada' OR NOT e.reimbursable
                    OR e.funding_state<>'adiantada_escritorio_pendente' OR lc.contact_id IS DISTINCT FROM $3
                    OR EXISTS(SELECT 1 FROM case_expense_title_links l WHERE l.firm_id=e.firm_id AND l.expense_id=e.id AND l.active)
                    OR e.client_fund_statement_id IS NOT NULL))")
                .bind(firm_id).bind(invoice_id).bind(self.client_contact_id).scalar::<bool>().await?.unwrap_or(true);
        if expense_reservation_mismatch {
            return Err(laravel::abort(404));
        }
        Ok(())
    }
}
