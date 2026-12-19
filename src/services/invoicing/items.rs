use laravel::crypt;
use laravel::db::{self, Transaction};
use serde_json::json;

use super::{audit_tx, field_error, lock_firm};

pub async fn add_time_entry(
    firm_id: i64,
    invoice_id: i64,
    time_entry_id: i64,
    audit_user_id: i64,
) -> laravel::Result<()> {
    db::transaction(async |tx|{
        lock_firm(tx,firm_id).await?;
        let client_id=tx.query("SELECT client_contact_id FROM invoices WHERE firm_id=$1 AND id=$2 AND status='rascunho' FOR UPDATE")
            .bind(firm_id).bind(invoice_id).scalar::<i64>().await?.ok_or_else(||laravel::abort(404))?;
        let entry=tx.query("SELECT te.legal_case_id,lc.contact_id,te.minutes,te.rate_cents_snapshot FROM time_entries te
            JOIN legal_cases lc ON lc.firm_id=te.firm_id AND lc.id=te.legal_case_id
            WHERE te.firm_id=$1 AND te.id=$2 AND te.status='aprovado' AND te.billable AND te.invoice_id IS NULL FOR UPDATE OF te")
            .bind(firm_id).bind(time_entry_id).select_one_as::<(i64,Option<i64>,i32,Option<i64>)>().await?.ok_or_else(||laravel::abort(404))?;
        if entry.1!=Some(client_id){return Err(laravel::abort(404));}
        let amount=crate::services::timesheets::amount_cents(entry.3.ok_or_else(||laravel::abort(422))?,entry.2).ok_or_else(||laravel::abort(422))?;
        let description=crypt::encrypt_string("Serviços advocatícios")?;
        let item_id = tx.query("INSERT INTO invoice_items(firm_id,invoice_id,kind,time_entry_id,description,quantity_minutes,amount_cents,reservation_active)
            VALUES($1,$2,'tempo',$3,$4,$5,$6,true) RETURNING id").bind(firm_id).bind(invoice_id).bind(time_entry_id).bind(description).bind(entry.2).bind(amount)
            .scalar::<i64>().await?.ok_or_else(||laravel::abort(500))?;
        tx.query("UPDATE time_entries SET invoice_id=$1 WHERE firm_id=$2 AND id=$3 AND status='aprovado' AND invoice_id IS NULL")
            .bind(invoice_id).bind(firm_id).bind(time_entry_id).update().await?;
        refresh_draft_total(tx,firm_id,invoice_id).await?;
        audit_tx(tx,firm_id,audit_user_id,"finance.invoice.item_added",invoice_id,json!({"kind":"tempo","item_id":item_id})).await
    }).await
}

pub async fn add_case_expense(
    firm_id: i64,
    invoice_id: i64,
    expense_id: i64,
    audit_user_id: i64,
) -> laravel::Result<()> {
    db::transaction(async |tx| add_case_expense_tx(tx, firm_id, invoice_id, expense_id, audit_user_id).await).await
}

async fn add_case_expense_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    invoice_id: i64,
    expense_id: i64,
    audit_user_id: i64,
) -> laravel::Result<()> {
    lock_firm(tx, firm_id).await?;
    let client_id = tx
        .query("SELECT client_contact_id FROM invoices WHERE firm_id=$1 AND id=$2 AND status='rascunho' FOR UPDATE")
        .bind(firm_id)
        .bind(invoice_id)
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let amount = check_billable_expense(tx, firm_id, client_id, expense_id).await?;
    super::drafts::attach_expense_to_invoice(tx, firm_id, invoice_id, expense_id).await?;
    let description = crypt::encrypt_string("Reembolso de despesas")?;
    let item_id = tx.query("INSERT INTO invoice_items(firm_id,invoice_id,kind,case_expense_id,description,amount_cents,legal_case_id_snapshot,case_number_snapshot)
            SELECT $1,$2,'despesa',$3,$4::text,$5,e.legal_case_id,CASE WHEN lc.is_sealed THEN 'Processo restrito' ELSE COALESCE(lc.case_number,lc.title) END
            FROM case_expenses e JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
            WHERE e.firm_id=$1 AND e.id=$3 RETURNING id")
        .bind(firm_id).bind(invoice_id).bind(expense_id).bind(description).bind(amount)
        .scalar::<i64>().await?.ok_or_else(|| laravel::abort(404))?;
    refresh_draft_total(tx, firm_id, invoice_id).await?;
    audit_tx(
        tx,
        firm_id,
        audit_user_id,
        "finance.invoice.item_added",
        invoice_id,
        json!({"kind":"despesa","item_id":item_id}),
    )
    .await
}

/// Locks the expense and checks it belongs to the client and is a reimbursable, receipted advance; returns its outstanding cents.
async fn check_billable_expense(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    client_id: i64,
    expense_id: i64,
) -> laravel::Result<i64> {
    let expense = tx.query("SELECT e.legal_case_id,lc.contact_id,e.incurred_on::text,
            case_expense_outstanding_cents(e.firm_id,e.id),
            e.invoice_id,e.status,e.funding_state,e.reimbursable,
            EXISTS(SELECT 1 FROM case_expense_receipts r WHERE r.firm_id=e.firm_id AND r.expense_id=e.id),
            EXISTS(SELECT 1 FROM case_expense_title_links l WHERE l.firm_id=e.firm_id AND l.expense_id=e.id AND l.active),
            e.client_fund_statement_id IS NOT NULL
            FROM case_expenses e JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
            WHERE e.firm_id=$1 AND e.id=$2 FOR UPDATE OF e")
        .bind(firm_id).bind(expense_id)
        .select_one_as::<(i64,Option<i64>,String,i64,Option<i64>,String,String,bool,bool,bool,bool)>()
        .await?.ok_or_else(|| laravel::abort(404))?;
    if expense.1 != Some(client_id) {
        return Err(laravel::abort(404));
    }
    if expense.4.is_some()
        || expense.5 != "registrada"
        || expense.6 != "adiantada_escritorio_pendente"
        || !expense.7
        || !expense.8
        || expense.9
        || expense.10
        || expense.3 <= 0
    {
        return Err(field_error(
            "expense_id",
            "Selecione uma despesa reembolsável com comprovante disponível.",
        ));
    }
    Ok(expense.3)
}

pub async fn refresh_case_expense_item(
    firm_id: i64,
    invoice_id: i64,
    item_id: i64,
    user_id: i64,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        let client_id = tx.query("SELECT client_contact_id FROM invoices WHERE firm_id=$1 AND id=$2 AND status='rascunho' FOR UPDATE")
            .bind(firm_id).bind(invoice_id).scalar::<i64>().await?.ok_or_else(|| laravel::abort(404))?;
        let expense_id = tx.query("SELECT case_expense_id FROM invoice_items WHERE firm_id=$1 AND invoice_id=$2 AND id=$3 AND kind='despesa'")
            .bind(firm_id).bind(invoice_id).bind(item_id).scalar::<i64>().await?.ok_or_else(|| laravel::abort(404))?;
        let expense = tx.query("SELECT e.legal_case_id,lc.contact_id,
                case_expense_outstanding_cents(e.firm_id,e.id),
                e.status,e.funding_state,e.reimbursable,
                EXISTS(SELECT 1 FROM case_expense_receipts r WHERE r.firm_id=e.firm_id AND r.expense_id=e.id),
                EXISTS(SELECT 1 FROM case_expense_title_links l WHERE l.firm_id=e.firm_id AND l.expense_id=e.id AND l.active),
                e.client_fund_statement_id IS NOT NULL
            FROM case_expenses e JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
            WHERE e.firm_id=$1 AND e.id=$2 FOR UPDATE OF e")
            .bind(firm_id).bind(expense_id)
            .select_one_as::<(i64,Option<i64>,i64,String,String,bool,bool,bool,bool)>().await?.ok_or_else(||laravel::abort(404))?;
        if expense.1 != Some(client_id) || !case_visible_to_tx(tx, firm_id, user_id, expense.0).await? {
            return Err(laravel::abort(404));
        }
        if !expense.6 {
            return Err(field_error("expense_ids", "Cada despesa reembolsável precisa de ao menos um comprovante."));
        }
        if expense.3 != "registrada" || expense.4 != "adiantada_escritorio_pendente" || !expense.5 || expense.7 || expense.8 || expense.2 <= 0 {
            return Err(field_error("expense_ids", "O valor a reembolsar da despesa mudou; atualize o rascunho"));
        }
        tx.query("SELECT id FROM invoice_items WHERE firm_id=$1 AND invoice_id=$2 AND id=$3 AND kind='despesa' FOR UPDATE")
            .bind(firm_id).bind(invoice_id).bind(item_id).select_as::<(i64,)>().await?.first().ok_or_else(||laravel::abort(404))?;
        tx.query("UPDATE invoice_items SET amount_cents=$1 WHERE firm_id=$2 AND invoice_id=$3 AND id=$4 AND kind='despesa'")
            .bind(expense.2).bind(firm_id).bind(invoice_id).bind(item_id).update().await?;
        refresh_draft_total(tx, firm_id, invoice_id).await?;
        audit_tx(tx, firm_id, user_id, "finance.invoice.item_updated", invoice_id, json!({"kind":"despesa","item_id":item_id})).await
    }).await
}

pub async fn add_manual_item(
    firm_id: i64,
    invoice_id: i64,
    description: &str,
    amount_brl: &str,
    audit_user_id: i64,
) -> laravel::Result<i64> {
    let cents =
        parse_brl_cents(amount_brl).ok_or_else(|| field_error("amount_brl", "Informe um valor em reais válido."))?;
    if description.trim().is_empty() || description.chars().count() > 140 || cents <= 0 {
        return Err(field_error("description", "Informe uma descrição e um valor positivo."));
    }
    let encrypted = crypt::encrypt_string(description.trim())?;
    db::transaction(async |tx|{
        lock_firm(tx,firm_id).await?;
        tx.query("SELECT id FROM invoices WHERE firm_id=$1 AND id=$2 AND status='rascunho' FOR UPDATE")
            .bind(firm_id).bind(invoice_id).select_as::<(i64,)>().await?.first().ok_or_else(||laravel::abort(404))?;
        let id=tx.query("INSERT INTO invoice_items(firm_id,invoice_id,kind,description,amount_cents) VALUES($1,$2,'manual',$3,$4) RETURNING id")
            .bind(firm_id).bind(invoice_id).bind(encrypted).bind(cents).scalar::<i64>().await?.ok_or_else(||laravel::abort(500))?;
        refresh_draft_total(tx,firm_id,invoice_id).await?;
        audit_tx(tx,firm_id,audit_user_id,"finance.invoice.item_added",invoice_id,json!({"kind":"manual","item_id":id})).await?;
        Ok(id)
    }).await
}

pub async fn remove_draft_item(firm_id: i64, invoice_id: i64, item_id: i64, audit_user_id: i64) -> laravel::Result<()> {
    db::transaction(async |tx|{
        lock_firm(tx,firm_id).await?;
        tx.query("SELECT id FROM invoices WHERE firm_id=$1 AND id=$2 AND status='rascunho' FOR UPDATE")
            .bind(firm_id).bind(invoice_id).select_as::<(i64,)>().await?.first().ok_or_else(||laravel::abort(404))?;
        let entry=tx.query("SELECT kind,time_entry_id FROM invoice_items WHERE firm_id=$1 AND invoice_id=$2 AND id=$3 FOR UPDATE")
            .bind(firm_id).bind(invoice_id).bind(item_id).select_one_as::<(String,Option<i64>)>().await?.ok_or_else(||laravel::abort(404))?;
        tx.query("SELECT set_config('actaz.invoice_draft_release','on',true)").statement().await?;
        tx.query("DELETE FROM invoice_items WHERE firm_id=$1 AND invoice_id=$2 AND id=$3")
            .bind(firm_id).bind(invoice_id).bind(item_id).delete().await?;
        if let Some(time_entry_id)=entry.1 {
            tx.query("UPDATE time_entries SET invoice_id=NULL WHERE firm_id=$1 AND id=$2 AND invoice_id=$3 AND status='aprovado'")
                .bind(firm_id).bind(time_entry_id).bind(invoice_id).update().await?;
        }
        refresh_draft_total(tx,firm_id,invoice_id).await?;
        audit_tx(tx,firm_id,audit_user_id,"finance.invoice.item_removed",invoice_id,json!({"kind":entry.0,"item_id":item_id})).await
    }).await
}

pub(super) async fn refresh_draft_total(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    invoice_id: i64,
) -> laravel::Result<()> {
    tx.query("UPDATE invoices SET gross_cents=(SELECT COALESCE(sum(amount_cents),0) FROM invoice_items WHERE firm_id=$1 AND invoice_id=$2 AND kind IN ('tempo','manual')),
        expense_cents=(SELECT COALESCE(sum(amount_cents),0) FROM invoice_items WHERE firm_id=$1 AND invoice_id=$2 AND kind='despesa'),
        net_cents=(SELECT COALESCE(sum(amount_cents),0) FROM invoice_items WHERE firm_id=$1 AND invoice_id=$2)
        WHERE firm_id=$1 AND id=$2 AND status='rascunho'")
        .bind(firm_id).bind(invoice_id).update().await?;
    Ok(())
}

pub(super) async fn case_visible_to_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    user_id: i64,
    case_id: i64,
) -> laravel::Result<bool> {
    Ok(tx.query("SELECT NOT lc.is_sealed
        OR EXISTS(SELECT 1 FROM case_members cm WHERE cm.firm_id=lc.firm_id AND cm.legal_case_id=lc.id AND cm.user_id=$2)
        OR EXISTS(SELECT 1 FROM firm_user fu JOIN profile_permission pp ON pp.profile_id=fu.profile_id
            JOIN permissions p ON p.id=pp.permission_id
            WHERE fu.firm_id=lc.firm_id AND fu.user_id=$2 AND fu.active AND p.key='law.cases.all.view')
        OR (NOT lc.strict_seal AND EXISTS(SELECT 1 FROM firm_user fu JOIN profile_permission pp ON pp.profile_id=fu.profile_id
            JOIN permissions p ON p.id=pp.permission_id
            WHERE fu.firm_id=lc.firm_id AND fu.user_id=$2 AND fu.active AND p.key='law.cases.sealed.manage'))
        FROM legal_cases lc WHERE lc.firm_id=$1 AND lc.id=$3")
        .bind(firm_id).bind(user_id).bind(case_id).scalar::<bool>().await?.unwrap_or(false))
}

fn parse_brl_cents(value: &str) -> Option<i64> {
    let value = value.trim().replace('.', "").replace(',', ".");
    if value.is_empty() || value.starts_with('-') {
        return None;
    }
    let (whole, fraction) = value.split_once('.').unwrap_or((&value, "0"));
    if whole.is_empty()
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || fraction.is_empty()
        || fraction.len() > 2
        || !fraction.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let units = whole.parse::<i64>().ok()?.checked_mul(100)?;
    let sub = if fraction.len() == 1 {
        fraction.parse::<i64>().ok()?.checked_mul(10)?
    } else {
        fraction.parse::<i64>().ok()?
    };
    units.checked_add(sub)
}
