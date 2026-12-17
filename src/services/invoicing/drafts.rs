use laravel::crypt::{self};
use laravel::db::{self};
use serde_json::json;

use super::{
    audit_contact_classification_tx, audit_tx, field_error, lock_firm, member_id, refresh_draft_total, valid_month,
};

// This command is intentionally explicit so each user-controlled draft field stays visible at call sites.
#[allow(clippy::too_many_arguments)]
pub async fn create_draft(
    firm_id: i64,
    client_id: i64,
    time_entry_ids: &[i64],
    competence_month: &str,
    public_body_payer: bool,
    client_is_company: Option<bool>,
    free_text: Option<&str>,
    created_by: i64,
) -> laravel::Result<i64> {
    create_draft_with_expenses(
        firm_id,
        client_id,
        time_entry_ids,
        &[],
        competence_month,
        public_body_payer,
        client_is_company,
        free_text,
        created_by,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn create_draft_with_expenses(
    firm_id: i64,
    client_id: i64,
    time_entry_ids: &[i64],
    case_expense_ids: &[i64],
    competence_month: &str,
    public_body_payer: bool,
    client_is_company: Option<bool>,
    free_text: Option<&str>,
    created_by: i64,
) -> laravel::Result<i64> {
    if (time_entry_ids.is_empty() && case_expense_ids.is_empty())
        || !valid_month(competence_month)
        || free_text.is_some_and(|text| text.trim().is_empty() || text.chars().count() > 255)
    {
        return Err(field_error(
            "time_entry_ids",
            "Selecione atividades aprovadas e informe a competência.",
        ));
    }
    let ids = time_entry_ids
        .iter()
        .copied()
        .collect::<std::collections::BTreeSet<_>>();
    if ids.len() != time_entry_ids.len() {
        return Err(field_error(
            "time_entry_ids",
            "A lista de atividades contém duplicidades.",
        ));
    }
    let expense_ids = case_expense_ids
        .iter()
        .copied()
        .collect::<std::collections::BTreeSet<_>>();
    if expense_ids.len() != case_expense_ids.len() {
        return Err(field_error("expense_ids", "A lista de despesas contém duplicidades."));
    }
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        let client = tx.query("SELECT contact_type FROM contacts WHERE firm_id=$1 AND id=$2")
            .bind(firm_id).bind(client_id).select_one_as::<(String,)>().await?.ok_or_else(|| laravel::abort(404))?;
        if client.0 != "client" { return Err(laravel::abort(404)); }
        let created_by_member = member_id(tx, firm_id, created_by).await?;
        if let Some(is_company)=client_is_company {
            tx.query("UPDATE contacts SET is_company=$1 WHERE firm_id=$2 AND id=$3 AND contact_type='client'")
                .bind(is_company).bind(firm_id).bind(client_id).update().await?;
            audit_contact_classification_tx(tx, firm_id, created_by, client_id).await?;
        }
        let encrypted_free_text=free_text.map(crypt::encrypt_string).transpose()?;
        let invoice_id = tx.query(
            "INSERT INTO invoices (firm_id,client_contact_id,competence_month,public_body_payer,free_text_encrypted,created_by)
             VALUES ($1,$2,$3::date,$4,$5,$6) RETURNING id")
            .bind(firm_id).bind(client_id).bind(competence_month).bind(public_body_payer).bind(encrypted_free_text).bind(created_by_member)
            .scalar::<i64>().await?.ok_or_else(|| laravel::abort(500))?;
        for id in ids {
            // Resolve each supplied id independently so a foreign or hidden case cannot be inferred from validation.
            let row = tx.query(
                "SELECT te.legal_case_id,lc.contact_id,te.minutes,te.rate_cents_snapshot
                 FROM time_entries te JOIN legal_cases lc ON lc.firm_id=te.firm_id AND lc.id=te.legal_case_id
                 WHERE te.firm_id=$1 AND te.id=$2 AND te.status='aprovado' AND te.billable AND te.invoice_id IS NULL FOR UPDATE OF te")
                .bind(firm_id).bind(id).select_one_as::<(i64,Option<i64>,i32,Option<i64>)>().await?.ok_or_else(|| laravel::abort(404))?;
            if row.1 != Some(client_id) { return Err(laravel::abort(404)); }
            let rate = row.3.ok_or_else(|| laravel::abort(422))?;
            let amount = crate::services::timesheets::amount_cents(rate,row.2).ok_or_else(|| laravel::abort(422))?;
            let encrypted = crypt::encrypt_string("Serviços advocatícios")?;
            tx.query("INSERT INTO invoice_items (firm_id,invoice_id,kind,time_entry_id,description,quantity_minutes,amount_cents,reservation_active)
                VALUES ($1,$2,'tempo',$3,$4,$5,$6,true)")
                .bind(firm_id).bind(invoice_id).bind(id).bind(encrypted).bind(row.2).bind(amount).insert().await?;
            tx.query("UPDATE time_entries SET invoice_id=$1 WHERE firm_id=$2 AND id=$3 AND status='aprovado' AND invoice_id IS NULL")
                .bind(invoice_id).bind(firm_id).bind(id).update().await?;
        }
        for expense_id in expense_ids {
            let expense = tx.query("SELECT e.legal_case_id,lc.contact_id,
                case_expense_outstanding_cents(e.firm_id,e.id),
                e.invoice_id,e.status,e.funding_state,e.reimbursable,
                EXISTS(SELECT 1 FROM case_expense_receipts r WHERE r.firm_id=e.firm_id AND r.expense_id=e.id),
                EXISTS(SELECT 1 FROM case_expense_title_links l WHERE l.firm_id=e.firm_id AND l.expense_id=e.id AND l.active),
                e.client_fund_statement_id IS NOT NULL
                FROM case_expenses e JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
                WHERE e.firm_id=$1 AND e.id=$2 FOR UPDATE OF e")
                .bind(firm_id).bind(expense_id)
                .select_one_as::<(i64,Option<i64>,i64,Option<i64>,String,String,bool,bool,bool,bool)>()
                .await?.ok_or_else(|| laravel::abort(404))?;
            if expense.1 != Some(client_id) { return Err(laravel::abort(404)); }
            if expense.3.is_some() || expense.4 != "registrada" || expense.5 != "adiantada_escritorio_pendente"
                || !expense.6 || !expense.7 || expense.8 || expense.9 || expense.2 <= 0 {
                return Err(field_error("expense_ids", "Selecione despesas reembolsáveis com comprovante disponível."));
            }
            tx.query("SELECT set_config('actaz.case_expense_invoice','on',true)").statement().await?;
            tx.query("UPDATE case_expenses SET invoice_id=$1 WHERE firm_id=$2 AND id=$3 AND invoice_id IS NULL")
                .bind(invoice_id).bind(firm_id).bind(expense_id).update().await?;
            tx.query("SELECT set_config('actaz.case_expense_invoice','off',true)").statement().await?;
            let encrypted = crypt::encrypt_string("Reembolso de despesas")?;
            let item_id = tx.query("INSERT INTO invoice_items(firm_id,invoice_id,kind,case_expense_id,description,amount_cents,legal_case_id_snapshot,case_number_snapshot)
                SELECT $1,$2,'despesa',$3,$4::text,$5,e.legal_case_id,
                    CASE WHEN lc.is_sealed THEN 'Processo restrito' ELSE COALESCE(lc.case_number,lc.title) END
                FROM case_expenses e JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
                WHERE e.firm_id=$1 AND e.id=$3 RETURNING id")
                .bind(firm_id).bind(invoice_id).bind(expense_id).bind(encrypted).bind(expense.2)
                .scalar::<i64>().await?.ok_or_else(||laravel::abort(404))?;
            audit_tx(tx,firm_id,created_by,"finance.invoice.item_added",invoice_id,
                json!({"kind":"despesa","item_id":item_id})).await?;
        }
        refresh_draft_total(tx, firm_id, invoice_id).await?;
        audit_tx(tx,firm_id,created_by,"finance.invoice.draft_created",invoice_id,json!({"kind":"invoice"})).await?;
        Ok(invoice_id)
    }).await
}
