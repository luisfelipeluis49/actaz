use crate::services::finance;
use laravel::crypt;
use laravel::db::{self, Transaction};
use serde_json::json;

use super::public_body::PublicRule;
use super::typed_withholding::TypedAmount;
use super::{
    TaxedFee, Withholding, audit_tx, case_visible_to_tx, field_error, lock_firm, member_id, month_ref,
    payer_public_body_tx, valid_dates, withholding_for,
};

pub async fn emit(
    firm_id: i64,
    invoice_id: i64,
    category_id: i64,
    due_on: &str,
    issued_on: &str,
    created_by: i64,
) -> laravel::Result<String> {
    emit_with_input(
        firm_id,
        invoice_id,
        Some(category_id),
        Some(due_on),
        Some(issued_on),
        created_by,
    )
    .await
}

pub async fn emit_with_input(
    firm_id: i64,
    invoice_id: i64,
    category_id: Option<i64>,
    due_on: Option<&str>,
    issued_on: Option<&str>,
    created_by: i64,
) -> laravel::Result<String> {
    db::transaction(async |tx| {
        emit_in_transaction(tx, firm_id, invoice_id, category_id, due_on, issued_on, created_by).await
    })
    .await
}

/// The draft invoice being issued.
struct Emission {
    firm_id: i64,
    invoice_id: i64,
    created_by: i64,
    client_contact_id: i64,
    competence_month: String,
    public_body_payer: bool,
    typed: Option<TypedAmount>,
}

/// Amounts stored on the issued invoice.
struct Amounts {
    gross: i64,
    expense_total: i64,
    fee_net: i64,
    total_due: i64,
    tax: Withholding,
    public_body_payer: bool,
}

pub async fn emit_in_transaction(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    invoice_id: i64,
    category_id: Option<i64>,
    due_on: Option<&str>,
    issued_on: Option<&str>,
    created_by: i64,
) -> laravel::Result<String> {
    lock_firm(tx, firm_id).await?;
    let emission = Emission::lock_draft_tx(tx, (firm_id, invoice_id), created_by).await?;
    emission.lock_rows_tx(tx).await?;
    emission.ensure_visible_tx(tx).await?;
    emission.ensure_emittable_tx(tx).await?;
    let category_id = category_id.ok_or_else(|| field_error("category_id", "Selecione uma categoria de receita."))?;
    let expense_category = emission.expense_category_tx(tx, category_id).await?;
    let (due_on, issued_on) = valid_dates(due_on, issued_on)?;
    emission.ensure_open_months_tx(tx, &issued_on).await?;
    let items = emission.items_tx(tx).await?;
    let (gross, expense_total) = item_totals(&items)?;
    emission.snapshot_items_tx(tx).await?;
    let amounts = emission.amounts_tx(tx, gross, expense_total, &issued_on).await?;
    let number = emission.next_number_tx(tx, &issued_on).await?;
    let dates = (number.as_str(), issued_on.as_str(), due_on);
    let titles = emission
        .create_titles_tx(tx, &amounts, (category_id, expense_category), dates)
        .await?;
    emission.persist_tx(tx, &amounts, titles, dates).await?;
    emission.mark_time_entries_billed_tx(tx, &items).await?;
    emission.audit_issued_tx(tx, titles).await?;
    Ok(number)
}

/// Fee and expense titles created for the invoice.
type Titles = (Option<i64>, Option<i64>);

impl Emission {
    /// The draft as it is stored now, locked until the end of the transaction.
    async fn lock_draft_tx(
        tx: &mut Transaction<'_>,
        (firm_id, invoice_id): (i64, i64),
        created_by: i64,
    ) -> laravel::Result<Self> {
        let (client_contact_id, competence_month, public_body_payer, cents, kind) = tx
            .query(
                "SELECT client_contact_id,competence_month::text,public_body_payer,typed_withheld_cents,typed_withheld_kind
                 FROM invoices WHERE firm_id=$1 AND id=$2 AND status='rascunho' FOR UPDATE",
            )
            .bind(firm_id)
            .bind(invoice_id)
            .select_one_as::<(i64, String, bool, Option<i64>, Option<String>)>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        Ok(Self {
            firm_id,
            invoice_id,
            created_by,
            client_contact_id,
            competence_month,
            public_body_payer,
            typed: TypedAmount::from_stored(cents, kind.as_deref()),
        })
    }

    /// The fee belongs to the competence month and the withheld taxes to the day of issue.
    async fn ensure_open_months_tx(&self, tx: &mut Transaction<'_>, issued_on: &str) -> laravel::Result<()> {
        finance::ensure_open_tx(tx, self.firm_id, "issued_on", issued_on).await?;
        if finance::is_closed_tx(tx, self.firm_id, &self.competence_month).await? {
            let way_out = "Faça o rascunho com um mês aberto";
            return Err(finance::closed_month_error("invoice", &self.competence_month, way_out));
        }
        Ok(())
    }

    /// Locks the items and what they reserve, in a stable order.
    async fn lock_rows_tx(&self, tx: &mut Transaction<'_>) -> laravel::Result<()> {
        let (firm_id, invoice_id) = (self.firm_id, self.invoice_id);
        tx.query("SELECT id FROM invoice_items WHERE firm_id=$1 AND invoice_id=$2 ORDER BY id FOR UPDATE")
            .bind(firm_id)
            .bind(invoice_id)
            .select_as::<(i64,)>()
            .await?;
        tx.query(
            "SELECT te.id FROM time_entries te JOIN invoice_items ii ON ii.firm_id=te.firm_id AND ii.time_entry_id=te.id
                WHERE te.firm_id=$1 AND ii.invoice_id=$2 AND ii.reservation_active ORDER BY te.id FOR UPDATE OF te",
        )
        .bind(firm_id)
        .bind(invoice_id)
        .select_as::<(i64,)>()
        .await?;
        tx.query(
            "SELECT e.id FROM case_expenses e JOIN invoice_items ii ON ii.firm_id=e.firm_id AND ii.case_expense_id=e.id
                WHERE e.firm_id=$1 AND ii.invoice_id=$2 AND ii.kind='despesa' ORDER BY e.id FOR UPDATE OF e",
        )
        .bind(firm_id)
        .bind(invoice_id)
        .select_as::<(i64,)>()
        .await?;
        Ok(())
    }

    /// The issuer must be able to see every case the invoice bills.
    async fn ensure_visible_tx(&self, tx: &mut Transaction<'_>) -> laravel::Result<()> {
        let (firm_id, invoice_id) = (self.firm_id, self.invoice_id);
        let case_ids = tx.query("SELECT te.legal_case_id FROM invoice_items ii JOIN time_entries te ON te.firm_id=ii.firm_id AND te.id=ii.time_entry_id
                    WHERE ii.firm_id=$1 AND ii.invoice_id=$2 AND ii.kind='tempo'
                UNION SELECT e.legal_case_id FROM invoice_items ii JOIN case_expenses e ON e.firm_id=ii.firm_id AND e.id=ii.case_expense_id
                    WHERE ii.firm_id=$1 AND ii.invoice_id=$2 AND ii.kind='despesa' ORDER BY 1")
                .bind(firm_id).bind(invoice_id).select_as::<(i64,)>().await?;
        for (case_id,) in case_ids {
            if !case_visible_to_tx(tx, firm_id, self.created_by, case_id).await? {
                return Err(laravel::abort(404));
            }
        }
        Ok(())
    }

    /// Expenses need receipts and an unchanged amount; time entries and expenses must still be reserved for this client.
    async fn ensure_emittable_tx(&self, tx: &mut Transaction<'_>) -> laravel::Result<()> {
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
                  AND ii.amount_cents > case_expense_outstanding_cents(e.firm_id,e.id))",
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

    /// The chosen fee category must be a fee category; returns the expense reimbursement category, if any.
    async fn expense_category_tx(&self, tx: &mut Transaction<'_>, category_id: i64) -> laravel::Result<Option<i64>> {
        let categories = tx
            .query(
                "SELECT id,code FROM finance_categories WHERE firm_id=$1 AND active AND nature='receita'
                AND (id=$2 OR code='reembolso_despesas') ORDER BY id FOR UPDATE",
            )
            .bind(self.firm_id)
            .bind(category_id)
            .select_as::<(i64, String)>()
            .await?;
        let fee_category = categories
            .iter()
            .find(|row| row.0 == category_id)
            .ok_or_else(|| laravel::abort(404))?;
        if fee_category.1 == "reembolso_despesas" {
            return Err(field_error(
                "category_id",
                "Selecione uma categoria de honorários, não de reembolso de despesas.",
            ));
        }
        Ok(categories
            .iter()
            .find(|row| row.1 == "reembolso_despesas")
            .map(|row| row.0))
    }

    /// (kind, time entry, expense, amount) of the items that bill.
    async fn items_tx(&self, tx: &mut Transaction<'_>) -> laravel::Result<Vec<InvoiceItem>> {
        let items=tx.query("SELECT ii.kind,ii.time_entry_id,ii.case_expense_id,ii.amount_cents FROM invoice_items ii
                WHERE ii.firm_id=$1 AND ii.invoice_id=$2 AND (ii.kind IN ('manual','despesa') OR ii.reservation_active) ORDER BY ii.time_entry_id NULLS LAST,ii.id FOR UPDATE")
                .bind(self.firm_id).bind(self.invoice_id).select_as::<InvoiceItem>().await?;
        Ok(items)
    }

    /// Freezes the case, rate and (encrypted) member name on each time item.
    async fn snapshot_items_tx(&self, tx: &mut Transaction<'_>) -> laravel::Result<()> {
        let (firm_id, invoice_id) = (self.firm_id, self.invoice_id);
        tx.query("UPDATE invoice_items ii SET billing_mode_snapshot=COALESCE(cfg.billing_mode,'por_hora'),mask_rates_snapshot=COALESCE(cfg.mask_rates,false),
                legal_case_id_snapshot=te.legal_case_id,case_number_snapshot=lc.case_number,minutes_snapshot=te.minutes,
                worked_on_snapshot=te.worked_on,rate_cents_snapshot=te.rate_cents_snapshot,band_code_snapshot=te.band_code_snapshot
                FROM time_entries te JOIN legal_cases lc ON lc.firm_id=te.firm_id AND lc.id=te.legal_case_id
                LEFT JOIN case_billing_configs cfg ON cfg.firm_id=te.firm_id AND cfg.legal_case_id=te.legal_case_id
                WHERE ii.firm_id=$1 AND ii.invoice_id=$2 AND ii.kind='tempo' AND ii.time_entry_id=te.id AND te.firm_id=ii.firm_id")
                .bind(firm_id).bind(invoice_id).update().await?;
        let member_names=tx.query("SELECT ii.id,u.name FROM invoice_items ii JOIN time_entries te ON te.firm_id=ii.firm_id AND te.id=ii.time_entry_id
                JOIN firm_user fu ON fu.firm_id=te.firm_id AND fu.id=te.membership_id JOIN users u ON u.id=fu.user_id
                WHERE ii.firm_id=$1 AND ii.invoice_id=$2 AND ii.kind='tempo' AND NOT ii.mask_rates_snapshot ORDER BY ii.id")
                .bind(firm_id).bind(invoice_id).select_as::<(i64,String)>().await?;
        for (item_id, name) in member_names {
            let encrypted = crypt::encrypt_string(&name)?;
            tx.query("UPDATE invoice_items SET member_name_snapshot=$1 WHERE firm_id=$2 AND id=$3")
                .bind(encrypted)
                .bind(firm_id)
                .bind(item_id)
                .update()
                .await?;
        }
        Ok(())
    }

    /// Computes the withholding and the amounts to receive.
    async fn amounts_tx(
        &self,
        tx: &mut Transaction<'_>,
        gross: i64,
        expense_total: i64,
        issued_on: &str,
    ) -> laravel::Result<Amounts> {
        let fee = TaxedFee {
            firm_id: self.firm_id,
            client_contact_id: self.client_contact_id,
            gross_cents: gross,
            competence_month: &self.competence_month,
            issued_on,
            public_body_payer: self.public_body_payer,
            typed: self.typed,
        };
        let tax = withholding_for(tx, &fee)
            .await?
            .map_err(|missing| field_error("iss_settings", &missing))?;
        let public_body_payer = payer_public_body_tx(tx, &fee).await?;
        let fee_net = gross
            .checked_sub(tax.total_cents())
            .ok_or_else(|| laravel::abort(422))?;
        let total_due = fee_net.checked_add(expense_total).ok_or_else(|| laravel::abort(422))?;
        if total_due <= 0 {
            return Err(field_error(
                "due_on",
                "O valor a receber deve ser positivo para criar os títulos.",
            ));
        }
        Ok(Amounts {
            gross,
            expense_total,
            fee_net,
            total_due,
            tax,
            public_body_payer,
        })
    }

    /// The next `YYYY/NNNNNN` number of the issue year.
    async fn next_number_tx(&self, tx: &mut Transaction<'_>, issued_on: &str) -> laravel::Result<String> {
        let year = issued_on.get(0..4).ok_or_else(|| laravel::abort(422))?;
        let count = tx
            .query("SELECT count(*)::bigint FROM invoices WHERE firm_id=$1 AND invoice_number LIKE $2")
            .bind(self.firm_id)
            .bind(format!("{year}/%"))
            .scalar::<i64>()
            .await?
            .unwrap_or(0)
            + 1;
        Ok(format!("{year}/{count:06}"))
    }

    /// Creates the fee title (net of withholding) and, if expenses are billed, the reimbursement title.
    async fn create_titles_tx(
        &self,
        tx: &mut Transaction<'_>,
        amounts: &Amounts,
        (category_id, expense_category): (i64, Option<i64>),
        (number, issued_on, due_on): (&str, &str, &str),
    ) -> laravel::Result<Titles> {
        let description = self.fee_description(number);
        let member = member_id(tx, self.firm_id, self.created_by).await?;
        let mut fee_title_id = None;
        if amounts.fee_net > 0 {
            let title = self.new_title(
                category_id,
                &description,
                number,
                amounts.fee_net,
                member,
                (issued_on, due_on),
            );
            fee_title_id = Some(finance::create_title_in_transaction(tx, self.firm_id, title).await?);
        }
        let mut expense_title_id = None;
        if amounts.expense_total > 0 {
            let category_id = expense_category.ok_or_else(|| laravel::abort(404))?;
            let expense_description = format!("Reembolso de despesas — Ref. {}", month_ref(&self.competence_month));
            let title = self.new_title(
                category_id,
                &expense_description,
                number,
                amounts.expense_total,
                member,
                (issued_on, due_on),
            );
            expense_title_id = Some(finance::create_title_in_transaction(tx, self.firm_id, title).await?);
        }
        Ok((fee_title_id, expense_title_id))
    }

    fn fee_description(&self, number: &str) -> String {
        format!(
            "Honorários advocatícios — Fatura nº {number} — Ref. {}",
            month_ref(&self.competence_month)
        )
    }

    fn new_title<'a>(
        &'a self,
        category_id: i64,
        description: &'a str,
        number: &'a str,
        amount_cents: i64,
        member: i64,
        (issued_on, due_on): (&'a str, &'a str),
    ) -> finance::NewTitle<'a> {
        finance::NewTitle {
            kind: "receber",
            category_id,
            default_account_id: None,
            contact_id: Some(self.client_contact_id),
            legal_case_id: None,
            description,
            document_number: Some(number),
            issued_on,
            due_on,
            competence_month: &self.competence_month,
            amount_cents,
            installments: 1,
            created_by: member,
            audit_user_id: self.created_by,
        }
    }

    /// Turns the draft into an issued invoice with its amounts and titles.
    async fn persist_tx(
        &self,
        tx: &mut Transaction<'_>,
        amounts: &Amounts,
        (fee_title_id, expense_title_id): Titles,
        (number, issued_on, due_on): (&str, &str, &str),
    ) -> laravel::Result<()> {
        let enc = crypt::encrypt_string(&self.fee_description(number))?;
        let tax = &amounts.tax;
        tx.query("SELECT set_config('actaz.invoice_emit','on',true)")
            .statement()
            .await?;
        tx.query("UPDATE invoices SET status='emitida',invoice_number=$1,issued_on=$2::date,due_on=$3::date,service_description=$4,
                gross_cents=$5,expense_cents=$6,irrf_cents=$7,csll_cents=$8,iss_cents=$9,net_cents=$10,contributions_calculated=$11,
                receivable_title_id=$12,expense_receivable_title_id=$13,iss_rate_bps=$16,public_body_payer=$17,irrf_calculated=$18,withholding_rule=$19
                WHERE firm_id=$14 AND id=$15")
                .bind(number).bind(issued_on).bind(due_on).bind(enc).bind(amounts.gross).bind(amounts.expense_total).bind(tax.irrf_cents).bind(tax.csll_cents).bind(tax.iss_cents)
                .bind(amounts.total_due).bind(tax.contributions_calculated).bind(fee_title_id).bind(expense_title_id).bind(self.firm_id).bind(self.invoice_id).bind(tax.iss_rate_bps).bind(amounts.public_body_payer).bind(tax.irrf_calculated).bind(tax.rule.map(PublicRule::code)).update().await?;
        Ok(())
    }

    async fn mark_time_entries_billed_tx(
        &self,
        tx: &mut Transaction<'_>,
        items: &[InvoiceItem],
    ) -> laravel::Result<()> {
        for entry_id in items.iter().filter(|item| item.0 == "tempo").filter_map(|item| item.1) {
            tx.query("UPDATE time_entries SET status='faturado' WHERE firm_id=$1 AND id=$2 AND invoice_id=$3 AND status='aprovado'")
                    .bind(self.firm_id).bind(entry_id).bind(self.invoice_id).update().await?;
        }
        Ok(())
    }

    async fn audit_issued_tx(&self, tx: &mut Transaction<'_>, titles: Titles) -> laravel::Result<()> {
        let mut metadata = match titles {
            (Some(title_id), None) => json!({"kind":"invoice","title_id":title_id}),
            (Some(fee_title_id), Some(expense_title_id)) => {
                json!({"kind":"invoice","fee_title_id":fee_title_id,"expense_title_id":expense_title_id})
            }
            (None, Some(expense_title_id)) => json!({"kind":"invoice","expense_title_id":expense_title_id}),
            (None, None) => return Err(laravel::abort(500)),
        };
        if let Some(typed) = self.typed {
            metadata["typed_withheld_cents"] = json!(typed.cents);
        }
        audit_tx(
            tx,
            self.firm_id,
            self.created_by,
            "finance.invoice.issued",
            self.invoice_id,
            metadata,
        )
        .await
    }
}

/// (kind, time entry id, expense id, amount) of an invoice item that bills.
type InvoiceItem = (String, Option<i64>, Option<i64>, i64);

/// Gross fees (time and manual items) and expense total; both must fit and sum to a positive amount.
fn item_totals(items: &[InvoiceItem]) -> laravel::Result<(i64, i64)> {
    let sum = |expenses: bool| {
        items
            .iter()
            .filter(|item| (item.0 == "despesa") == expenses)
            .try_fold(0_i64, |sum, item| sum.checked_add(item.3))
            .ok_or_else(|| laravel::abort(422))
    };
    let (gross, expense_total) = (sum(false)?, sum(true)?);
    if gross.checked_add(expense_total).unwrap_or(0) <= 0 {
        return Err(field_error("time_entry_ids", "A fatura deve ter valor positivo."));
    }
    Ok((gross, expense_total))
}
