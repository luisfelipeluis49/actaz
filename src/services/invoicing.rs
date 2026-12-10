//! Invoice queue, reservations, emission and cancellation (#45).
use laravel::crypt::{self, Encrypted};
use laravel::db::{self, AnyTransaction};
use laravel::validation::InvalidInput;
use serde::Serialize;
use serde_json::json;

use super::{case_expenses, finance};

#[derive(Debug, Serialize, db::FromRow)]
pub struct QueueRow {
    pub time_entry_id: i64,
    pub client_id: i64,
    pub client_name: String,
    pub legal_case_id: i64,
    pub case_label: String,
    pub is_sealed: bool,
    pub minutes: i32,
    pub band_code: String,
    pub amount_cents: String,
}

#[derive(Debug, Serialize)]
pub struct ExpenseQueueRow {
    pub expense_id: i64,
    pub client_id: i64,
    pub client_name: String,
    pub legal_case_id: i64,
    pub case_label: String,
    pub incurred_on: String,
    pub amount_cents: String,
}

#[derive(Debug, Serialize, db::FromRow)]
pub struct InvoiceRow {
    pub id: i64,
    pub client_contact_id: i64,
    pub client_name: String,
    pub status: String,
    pub invoice_number: Option<String>,
    pub issued_on: Option<String>,
    pub due_on: Option<String>,
    pub competence_month: String,
    pub gross_cents: String,
    pub expense_cents: String,
    pub irrf_cents: String,
    pub csrf_cents: String,
    pub iss_cents: String,
    pub net_cents: String,
    pub nsfe_number: Option<String>,
    pub nsfe_issued_on: Option<String>,
    pub has_nsfe_xml: bool,
    pub has_free_text: bool,
}

#[derive(Debug, Serialize)]
pub struct InvoiceItemRow {
    pub id: i64,
    pub invoice_id: i64,
    pub kind: String,
    pub description: String,
    pub quantity_minutes: Option<i32>,
    pub amount_cents: String,
}

#[derive(db::FromRow)]
struct StoredInvoiceItem {
    id: i64,
    invoice_id: i64,
    kind: String,
    description: Encrypted<String>,
    quantity_minutes: Option<i32>,
    amount_cents: i64,
}

#[derive(db::FromRow)]
struct StoredInvoiceText {
    id: i64,
    firm_id: i64,
    free_text_encrypted: Option<Encrypted<String>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Withholding {
    pub irrf_cents: i64,
    pub csrf_cents: i64,
    pub iss_cents: i64,
    pub csrf_cumulative_cents: i64,
}

// Keep the fiscal facts explicit: callers should be able to audit the exact inputs to each rule.
#[allow(clippy::too_many_arguments)]
pub fn calculate_withholding(
    gross_cents: i64,
    previous_month_gross_cents: i64,
    previous_month_csrf_cents: i64,
    legal_form: &str,
    tax_regime: &str,
    client_is_company: bool,
    iss_retention_bps: i32,
    iss_fixo: bool,
) -> Withholding {
    // TODO(#50): autonomous-lawyer IRPF/INSS calculations remain with the tomador and RPA workflow.
    if gross_cents <= 0 || legal_form == "autonomo_pf" || tax_regime == "simples_nacional" || !client_is_company {
        return Withholding {
            irrf_cents: 0,
            csrf_cents: 0,
            iss_cents: 0,
            csrf_cumulative_cents: 0,
        };
    }
    let irrf = round_bps(gross_cents, 150);
    let irrf_cents = if irrf > 1_000 { irrf } else { 0 };
    let cumulative = round_bps(previous_month_gross_cents.saturating_add(gross_cents), 465);
    let csrf_cents = if cumulative > 1_000 {
        cumulative.saturating_sub(previous_month_csrf_cents).max(0)
    } else {
        0
    };
    let iss_cents = if iss_fixo {
        0
    } else {
        round_bps(gross_cents, iss_retention_bps)
    };
    Withholding {
        irrf_cents,
        csrf_cents,
        iss_cents,
        csrf_cumulative_cents: cumulative,
    }
}

/// Withholding of an invoice of `gross_cents` issued on `issued_on`: the exact inputs emission uses (the firm's fiscal
/// facts, whether the client is a company, and the client's gross and CSRF already issued that month). Shared with the
/// read-only preview (#72) so the preview can never drift from what `emit` stores.
async fn withholding_for(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    client_contact_id: i64,
    gross_cents: i64,
    issued_on: &str,
) -> laravel::Result<Withholding> {
    let fiscal = tx
        .query("SELECT legal_form,tax_regime,iss_retention_bps,iss_fixo FROM firms WHERE id=$1")
        .bind(firm_id)
        .select_one_as::<(String, String, i32, bool)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let is_company = tx
        .query("SELECT is_company FROM contacts WHERE firm_id=$1 AND id=$2")
        .bind(firm_id)
        .bind(client_contact_id)
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    let month_prior=tx.query("SELECT COALESCE(sum(gross_cents) FILTER (WHERE status='emitida'),0)::bigint,
            COALESCE(sum(csrf_cents),0)::bigint FROM invoices
            WHERE firm_id=$1 AND client_contact_id=$2 AND status IN ('emitida','cancelada')
              AND issued_on >= date_trunc('month',$3::date) AND issued_on < date_trunc('month',$3::date)+interval '1 month'")
            .bind(firm_id).bind(client_contact_id).bind(issued_on).select_one_as::<(i64,i64)>().await?.unwrap_or((0,0));
    Ok(calculate_withholding(
        gross_cents,
        month_prior.0,
        month_prior.1,
        &fiscal.0,
        &fiscal.1,
        is_company,
        fiscal.2,
        fiscal.3,
    ))
}

/// Read-only withholding preview of a draft invoice, as it would be issued today (#72). Changes nothing.
pub async fn preview_withholding(firm_id: i64, invoice_id: i64) -> laravel::Result<Option<WithholdingPreview>> {
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date().to_string();
    db::transaction(async |tx| {
        let Some(client_contact_id) = tx
            .query("SELECT client_contact_id FROM invoices WHERE firm_id=$1 AND id=$2 AND status='rascunho'")
            .bind(firm_id)
            .bind(invoice_id)
            .scalar::<i64>()
            .await?
        else {
            return Ok(None);
        };
        // Same items as emission: manual items and reserved time entries are fees; expense items are reimbursements.
        let gross = tx
            .query(
                "SELECT COALESCE(sum(amount_cents),0)::bigint FROM invoice_items
                 WHERE firm_id=$1 AND invoice_id=$2 AND kind<>'despesa' AND (kind='manual' OR reservation_active)",
            )
            .bind(firm_id)
            .bind(invoice_id)
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
        let tax = withholding_for(tx, firm_id, client_contact_id, gross, &today).await?;
        Ok(Some(WithholdingPreview {
            gross_cents: gross.to_string(),
            irrf_cents: tax.irrf_cents.to_string(),
            csrf_cents: tax.csrf_cents.to_string(),
            iss_cents: tax.iss_cents.to_string(),
            net_cents: (gross - tax.irrf_cents - tax.csrf_cents - tax.iss_cents).to_string(),
        }))
    })
    .await
}

#[derive(Debug, Serialize)]
pub struct WithholdingPreview {
    pub gross_cents: String,
    pub irrf_cents: String,
    pub csrf_cents: String,
    pub iss_cents: String,
    pub net_cents: String,
}

fn round_bps(cents: i64, basis_points: i32) -> i64 {
    ((i128::from(cents) * i128::from(basis_points) + 5_000) / 10_000) as i64
}

pub async fn queue(firm_id: i64) -> laravel::Result<Vec<QueueRow>> {
    // TODO(#42): add case-fee milestones after their approval workflow is available.
    let rows = db::query!(
        "SELECT te.id AS time_entry_id, c.id AS client_id, c.name AS client_name, lc.id AS legal_case_id,
           COALESCE(lc.case_number, lc.title) AS case_label,
           lc.is_sealed, te.minutes, te.band_code_snapshot AS band_code,
           trunc((te.rate_cents_snapshot::numeric * te.minutes + 30) / 60)::bigint::text AS amount_cents
         FROM time_entries te JOIN legal_cases lc ON lc.firm_id=te.firm_id AND lc.id=te.legal_case_id
         JOIN contacts c ON c.firm_id=lc.firm_id AND c.id=lc.contact_id
         WHERE te.firm_id={firm_id} AND te.status='aprovado' AND te.billable AND te.invoice_id IS NULL AND c.contact_type='client'
         ORDER BY c.name,c.id,lc.id,te.worked_on,te.id"
    ).select_as::<QueueRow>().await?;
    Ok(rows)
}

pub async fn expense_queue(firm_id: i64) -> laravel::Result<Vec<ExpenseQueueRow>> {
    let clients = db::query!(
        "SELECT DISTINCT lc.contact_id FROM case_expenses e
         JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
         WHERE e.firm_id={firm_id} AND e.invoice_id IS NULL AND e.status='registrada'
           AND e.funding_state='adiantada_escritorio_pendente' AND e.reimbursable
           AND EXISTS(SELECT 1 FROM case_expense_receipts r WHERE r.firm_id=e.firm_id AND r.expense_id=e.id)
           AND lc.contact_id IS NOT NULL ORDER BY lc.contact_id"
    )
    .select_as::<(i64,)>()
    .await?;
    let mut result = Vec::new();
    for (client_id,) in clients {
        for expense in case_expenses::list_unbilled_reimbursable(firm_id, client_id).await? {
            if let (Some(legal_case_id), Some(client_name)) = (expense.legal_case_id, expense.contact_name) {
                result.push(ExpenseQueueRow {
                    expense_id: expense.id,
                    client_id,
                    client_name,
                    legal_case_id,
                    case_label: expense.case_reference,
                    incurred_on: expense.incurred_on,
                    amount_cents: expense.amount_cents,
                });
            }
        }
    }
    result.sort_by(|left, right| {
        (
            &left.client_name,
            left.client_id,
            left.legal_case_id,
            &left.incurred_on,
            left.expense_id,
        )
            .cmp(&(
                &right.client_name,
                right.client_id,
                right.legal_case_id,
                &right.incurred_on,
                right.expense_id,
            ))
    });
    Ok(result)
}

pub async fn invoices(firm_id: i64) -> laravel::Result<Vec<InvoiceRow>> {
    db::query!(
        "SELECT i.id,i.client_contact_id,c.name AS client_name,i.status,i.invoice_number,i.issued_on::text AS issued_on,
         i.due_on::text AS due_on,i.competence_month::text AS competence_month,i.gross_cents::text AS gross_cents,
         i.expense_cents::text AS expense_cents,
         i.irrf_cents::text AS irrf_cents,i.csrf_cents::text AS csrf_cents,i.iss_cents::text AS iss_cents,
         i.net_cents::text AS net_cents,i.nsfe_number,i.nsfe_issued_on::text AS nsfe_issued_on,i.nsfe_xml_encrypted IS NOT NULL AS has_nsfe_xml
         ,(i.free_text_encrypted IS NOT NULL OR EXISTS (
             SELECT 1 FROM invoice_items ii WHERE ii.firm_id=i.firm_id AND ii.invoice_id=i.id AND ii.kind='manual'
           )) AS has_free_text
         FROM invoices i JOIN contacts c ON c.firm_id=i.firm_id AND c.id=i.client_contact_id
         WHERE i.firm_id={firm_id} ORDER BY i.created_at DESC,i.id DESC"
    )
    .select_as::<InvoiceRow>()
    .await
}

pub async fn draft_items(firm_id: i64, invoice_id: i64) -> laravel::Result<Vec<InvoiceItemRow>> {
    let rows = db::query!(
        "SELECT id,invoice_id,kind,description,quantity_minutes,amount_cents
        FROM invoice_items WHERE firm_id={firm_id} AND invoice_id={invoice_id} ORDER BY id"
    )
    .select_as::<StoredInvoiceItem>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| InvoiceItemRow {
            id: row.id,
            invoice_id: row.invoice_id,
            kind: row.kind,
            description: row.description.as_str().to_owned(),
            quantity_minutes: row.quantity_minutes,
            amount_cents: row.amount_cents.to_string(),
        })
        .collect())
}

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
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        let client_id = tx.query("SELECT client_contact_id FROM invoices WHERE firm_id=$1 AND id=$2 AND status='rascunho' FOR UPDATE")
            .bind(firm_id).bind(invoice_id).scalar::<i64>().await?.ok_or_else(|| laravel::abort(404))?;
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
        if expense.1 != Some(client_id) { return Err(laravel::abort(404)); }
        if expense.4.is_some() || expense.5 != "registrada" || expense.6 != "adiantada_escritorio_pendente"
            || !expense.7 || !expense.8 || expense.9 || expense.10 || expense.3 <= 0 {
            return Err(field_error("expense_id", "Selecione uma despesa reembolsável com comprovante disponível."));
        }
        tx.query("SELECT set_config('actaz.case_expense_invoice','on',true)").statement().await?;
        tx.query("UPDATE case_expenses SET invoice_id=$1 WHERE firm_id=$2 AND id=$3 AND invoice_id IS NULL")
            .bind(invoice_id).bind(firm_id).bind(expense_id).update().await?;
        tx.query("SELECT set_config('actaz.case_expense_invoice','off',true)").statement().await?;
        let description = crypt::encrypt_string("Reembolso de despesas")?;
        let item_id = tx.query("INSERT INTO invoice_items(firm_id,invoice_id,kind,case_expense_id,description,amount_cents,legal_case_id_snapshot,case_number_snapshot)
            SELECT $1,$2,'despesa',$3,$4,$5,e.legal_case_id,CASE WHEN lc.is_sealed THEN 'Processo restrito' ELSE COALESCE(lc.case_number,lc.title) END
            FROM case_expenses e JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
            WHERE e.firm_id=$1 AND e.id=$3 RETURNING id")
            .bind(firm_id).bind(invoice_id).bind(expense_id).bind(description).bind(expense.3)
            .scalar::<i64>().await?.ok_or_else(|| laravel::abort(404))?;
        refresh_draft_total(tx, firm_id, invoice_id).await?;
        audit_tx(tx, firm_id, audit_user_id, "finance.invoice.item_added", invoice_id,
            json!({"kind":"despesa","item_id":item_id})).await
    }).await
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

async fn refresh_draft_total(tx: &mut AnyTransaction<'_>, firm_id: i64, invoice_id: i64) -> laravel::Result<()> {
    tx.query("UPDATE invoices SET gross_cents=(SELECT COALESCE(sum(amount_cents),0) FROM invoice_items WHERE firm_id=$1 AND invoice_id=$2 AND kind IN ('tempo','manual')),
        expense_cents=(SELECT COALESCE(sum(amount_cents),0) FROM invoice_items WHERE firm_id=$1 AND invoice_id=$2 AND kind='despesa'),
        net_cents=(SELECT COALESCE(sum(amount_cents),0) FROM invoice_items WHERE firm_id=$1 AND invoice_id=$2)
        WHERE firm_id=$1 AND id=$2 AND status='rascunho'")
        .bind(firm_id).bind(invoice_id).update().await?;
    Ok(())
}

async fn case_visible_to_tx(
    tx: &mut AnyTransaction<'_>,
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
                SELECT $1,$2,'despesa',$3,$4,$5,e.legal_case_id,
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

pub async fn emit_in_transaction(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    invoice_id: i64,
    category_id: Option<i64>,
    due_on: Option<&str>,
    issued_on: Option<&str>,
    created_by: i64,
) -> laravel::Result<String> {
    lock_firm(tx, firm_id).await?;
    let invoice = tx.query("SELECT client_contact_id,competence_month::text,public_body_payer FROM invoices WHERE firm_id=$1 AND id=$2 AND status='rascunho' FOR UPDATE")
            .bind(firm_id).bind(invoice_id).select_one_as::<(i64,String,bool)>().await?.ok_or_else(|| laravel::abort(404))?;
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
    let case_ids = tx.query("SELECT te.legal_case_id FROM invoice_items ii JOIN time_entries te ON te.firm_id=ii.firm_id AND te.id=ii.time_entry_id
                WHERE ii.firm_id=$1 AND ii.invoice_id=$2 AND ii.kind='tempo'
            UNION SELECT e.legal_case_id FROM invoice_items ii JOIN case_expenses e ON e.firm_id=ii.firm_id AND e.id=ii.case_expense_id
                WHERE ii.firm_id=$1 AND ii.invoice_id=$2 AND ii.kind='despesa' ORDER BY 1")
            .bind(firm_id).bind(invoice_id).select_as::<(i64,)>().await?;
    for (case_id,) in case_ids {
        if !case_visible_to_tx(tx, firm_id, created_by, case_id).await? {
            return Err(laravel::abort(404));
        }
    }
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
    let reservation_mismatch=tx.query("SELECT EXISTS(SELECT 1 FROM invoice_items ii
            JOIN time_entries te ON te.firm_id=ii.firm_id AND te.id=ii.time_entry_id
            JOIN legal_cases lc ON lc.firm_id=te.firm_id AND lc.id=te.legal_case_id
            WHERE ii.firm_id=$1 AND ii.invoice_id=$2 AND ii.reservation_active
              AND (te.status<>'aprovado' OR NOT te.billable OR te.invoice_id IS DISTINCT FROM ii.invoice_id OR lc.contact_id IS DISTINCT FROM $3))")
            .bind(firm_id).bind(invoice_id).bind(invoice.0).scalar::<bool>().await?.unwrap_or(true);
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
            .bind(firm_id).bind(invoice_id).bind(invoice.0).scalar::<bool>().await?.unwrap_or(true);
    if expense_reservation_mismatch {
        return Err(laravel::abort(404));
    }
    let category_id = category_id.ok_or_else(|| field_error("category_id", "Selecione uma categoria de receita."))?;
    let categories = tx
        .query(
            "SELECT id,code FROM finance_categories WHERE firm_id=$1 AND active AND nature='receita'
            AND (id=$2 OR code='reembolso_despesas') ORDER BY id FOR UPDATE",
        )
        .bind(firm_id)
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
    let expense_category = categories
        .iter()
        .find(|row| row.1 == "reembolso_despesas")
        .map(|row| row.0);
    let due_on = due_on.ok_or_else(|| field_error("due_on", "Informe uma data de vencimento válida."))?;
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date().to_string();
    let issued_on = issued_on.unwrap_or(&today);
    if !valid_date(due_on) || !valid_date(issued_on) {
        return Err(field_error("due_on", "Informe datas válidas."));
    }
    let items=tx.query("SELECT ii.kind,ii.time_entry_id,ii.case_expense_id,ii.amount_cents FROM invoice_items ii
            WHERE ii.firm_id=$1 AND ii.invoice_id=$2 AND (ii.kind IN ('manual','despesa') OR ii.reservation_active) ORDER BY ii.time_entry_id NULLS LAST,ii.id FOR UPDATE")
            .bind(firm_id).bind(invoice_id).select_as::<(String,Option<i64>,Option<i64>,i64)>().await?;
    let gross = items
        .iter()
        .filter(|item| item.0 != "despesa")
        .try_fold(0_i64, |sum, item| sum.checked_add(item.3))
        .ok_or_else(|| laravel::abort(422))?;
    let expense_total = items
        .iter()
        .filter(|item| item.0 == "despesa")
        .try_fold(0_i64, |sum, item| sum.checked_add(item.3))
        .ok_or_else(|| laravel::abort(422))?;
    if gross.checked_add(expense_total).unwrap_or(0) <= 0 {
        return Err(field_error("time_entry_ids", "A fatura deve ter valor positivo."));
    }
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
    tx.query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!(
            "actaz.invoice.csrf:{firm_id}:{}:{}",
            invoice.0,
            &issued_on[..7]
        ))
        .statement()
        .await?;
    let tax = withholding_for(tx, firm_id, invoice.0, gross, issued_on).await?;
    let withheld = tax
        .irrf_cents
        .saturating_add(tax.csrf_cents)
        .saturating_add(tax.iss_cents);
    let fee_net = gross.checked_sub(withheld).ok_or_else(|| laravel::abort(422))?;
    let total_due = fee_net.checked_add(expense_total).ok_or_else(|| laravel::abort(422))?;
    if total_due <= 0 {
        return Err(field_error(
            "due_on",
            "O valor a receber deve ser positivo para criar os títulos.",
        ));
    }
    let year = issued_on.get(0..4).ok_or_else(|| laravel::abort(422))?;
    let count = tx
        .query("SELECT count(*)::bigint FROM invoices WHERE firm_id=$1 AND invoice_number LIKE $2")
        .bind(firm_id)
        .bind(format!("{year}/%"))
        .scalar::<i64>()
        .await?
        .unwrap_or(0)
        + 1;
    let number = format!("{year}/{count:06}");
    let description = format!(
        "Honorários advocatícios — Fatura nº {number} — Ref. {}",
        month_ref(&invoice.1)
    );
    let member = member_id(tx, firm_id, created_by).await?;
    let fee_title_id = if fee_net > 0 {
        Some(
            finance::create_title_in_transaction(
                tx,
                firm_id,
                finance::NewTitle {
                    kind: "receber",
                    category_id,
                    default_account_id: None,
                    contact_id: Some(invoice.0),
                    legal_case_id: None,
                    description: &description,
                    document_number: Some(&number),
                    issued_on,
                    due_on,
                    competence_month: &invoice.1,
                    amount_cents: fee_net,
                    installments: 1,
                    created_by: member,
                    audit_user_id: created_by,
                },
            )
            .await?,
        )
    } else {
        None
    };
    let expense_title_id = if expense_total > 0 {
        let category_id = expense_category.ok_or_else(|| laravel::abort(404))?;
        let expense_description = format!("Reembolso de despesas — Ref. {}", month_ref(&invoice.1));
        Some(
            finance::create_title_in_transaction(
                tx,
                firm_id,
                finance::NewTitle {
                    kind: "receber",
                    category_id,
                    default_account_id: None,
                    contact_id: Some(invoice.0),
                    legal_case_id: None,
                    description: &expense_description,
                    document_number: Some(&number),
                    issued_on,
                    due_on,
                    competence_month: &invoice.1,
                    amount_cents: expense_total,
                    installments: 1,
                    created_by: member,
                    audit_user_id: created_by,
                },
            )
            .await?,
        )
    } else {
        None
    };
    let enc = crypt::encrypt_string(&description)?;
    tx.query("SELECT set_config('actaz.invoice_emit','on',true)")
        .statement()
        .await?;
    tx.query("UPDATE invoices SET status='emitida',invoice_number=$1,issued_on=$2::date,due_on=$3::date,service_description=$4,
            gross_cents=$5,expense_cents=$6,irrf_cents=$7,csrf_cents=$8,iss_cents=$9,net_cents=$10,csrf_cumulative_cents=$11,
            receivable_title_id=$12,expense_receivable_title_id=$13
            WHERE firm_id=$14 AND id=$15")
            .bind(&number).bind(issued_on).bind(due_on).bind(enc).bind(gross).bind(expense_total).bind(tax.irrf_cents).bind(tax.csrf_cents).bind(tax.iss_cents)
            .bind(total_due).bind(tax.csrf_cumulative_cents).bind(fee_title_id).bind(expense_title_id).bind(firm_id).bind(invoice_id).update().await?;
    for item in &items {
        if item.0 != "tempo" {
            continue;
        }
        let Some(entry_id) = item.1 else {
            continue;
        };
        tx.query("UPDATE time_entries SET status='faturado' WHERE firm_id=$1 AND id=$2 AND invoice_id=$3 AND status='aprovado'")
                .bind(firm_id).bind(entry_id).bind(invoice_id).update().await?;
    }
    let issuance_metadata = match (fee_title_id, expense_title_id) {
        (Some(title_id), None) => json!({"kind":"invoice","title_id":title_id}),
        (Some(fee_title_id), Some(expense_title_id)) => {
            json!({"kind":"invoice","fee_title_id":fee_title_id,"expense_title_id":expense_title_id})
        }
        (None, Some(expense_title_id)) => json!({"kind":"invoice","expense_title_id":expense_title_id}),
        (None, None) => return Err(laravel::abort(500)),
    };
    audit_tx(
        tx,
        firm_id,
        created_by,
        "finance.invoice.issued",
        invoice_id,
        issuance_metadata,
    )
    .await?;
    Ok(number)
}

pub async fn cancel(firm_id: i64, invoice_id: i64, reason: &str, audit_user_id: i64) -> laravel::Result<()> {
    if reason.trim().is_empty() || reason.chars().count() > 160 {
        return Err(field_error(
            "reason",
            "Informe o motivo do cancelamento (até 160 caracteres).",
        ));
    }
    let encrypted_reason = crypt::encrypt_string(reason.trim())?;
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        let invoice = tx
            .query("SELECT status,receivable_title_id,expense_receivable_title_id FROM invoices WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id)
            .bind(invoice_id)
            .select_one_as::<(String, Option<i64>,Option<i64>)>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        if invoice.0 != "emitida" {
            return Err(laravel::abort(404));
        }
        tx.query("SELECT set_config('actaz.invoice_cancel','on',true)")
            .statement()
            .await?;
        for title in [invoice.1,invoice.2].into_iter().flatten().collect::<Vec<_>>() {
            finance::cancel_title_in_transaction_with_encrypted_reason(
                tx, firm_id, title, reason, &encrypted_reason, audit_user_id,
            ).await?;
        }
        tx.query("UPDATE invoices SET status='cancelada',cancellation_reason_encrypted=$1 WHERE firm_id=$2 AND id=$3")
            .bind(&encrypted_reason)
            .bind(firm_id)
            .bind(invoice_id)
            .update()
            .await?;
        audit_tx(
            tx,
            firm_id,
            audit_user_id,
            "finance.invoice.cancelled",
            invoice_id,
            json!({"kind":"invoice"}),
        )
        .await?;
        Ok(())
    })
    .await
}

pub async fn delete_draft(firm_id: i64, invoice_id: i64, audit_user_id: i64) -> laravel::Result<()> {
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        let status = tx
            .query("SELECT status FROM invoices WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id)
            .bind(invoice_id)
            .select_one_as::<(String,)>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        if status.0 != "rascunho" {
            return Err(laravel::abort(404));
        }
        let tax_proceeding_open = tx
            .query("SELECT finance_tax_proceeding_open FROM firms WHERE id=$1")
            .bind(firm_id)
            .scalar::<bool>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        if tax_proceeding_open {
            return Err(laravel::abort(422));
        }
        tx.query("SELECT set_config('actaz.invoice_draft_release','on',true)")
            .statement()
            .await?;
        tx.query("DELETE FROM invoice_items WHERE firm_id=$1 AND invoice_id=$2")
            .bind(firm_id)
            .bind(invoice_id)
            .delete()
            .await?;
        tx.query("UPDATE time_entries SET invoice_id=NULL WHERE firm_id=$1 AND invoice_id=$2 AND status='aprovado'")
            .bind(firm_id)
            .bind(invoice_id)
            .update()
            .await?;
        tx.query("SELECT set_config('actaz.invoice_draft_delete','on',true)")
            .statement()
            .await?;
        tx.query("DELETE FROM invoices WHERE firm_id=$1 AND id=$2")
            .bind(firm_id)
            .bind(invoice_id)
            .delete()
            .await?;
        audit_tx(
            tx,
            firm_id,
            audit_user_id,
            "finance.invoice.draft_deleted",
            invoice_id,
            json!({"kind":"invoice"}),
        )
        .await
    })
    .await
}

pub async fn update_nsfe(
    firm_id: i64,
    invoice_id: i64,
    number: Option<&str>,
    issued_on: Option<&str>,
    xml: Option<&str>,
    audit_user_id: i64,
) -> laravel::Result<bool> {
    if number.is_some() != issued_on.is_some()
        || number.is_some_and(|v| v.trim().is_empty() || v.len() > 80)
        || issued_on.is_some_and(|v| !valid_date(v))
        || (number.is_none() && issued_on.is_some())
        || xml.is_some_and(|value| value.len() > 1_048_576 || !is_well_formed_xml(value))
    {
        return Err(field_error("nsfe_number", "Informe os dados da NFS-e válidos."));
    }
    db::transaction(async |tx| {
        let current = tx.query("SELECT status,nsfe_number,nsfe_issued_on::text,nsfe_xml_encrypted FROM invoices WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id)
            .bind(invoice_id)
            .select_one_as::<(String,Option<String>,Option<String>,Option<Encrypted<String>>)>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        if !matches!(current.0.as_str(), "emitida" | "cancelada") { return Err(laravel::abort(404)); }
        let submitted_xml = xml.map(str::to_owned).or_else(|| current.3.as_ref().map(|value| value.as_str().to_owned()));
        let current_xml = current.3.as_ref().map(|value| value.as_str());
        if current.1.as_deref() == number && current.2.as_deref() == issued_on && current_xml == submitted_xml.as_deref() {
            return Ok(false);
        }
        if current.1.is_some() || current.2.is_some() || current.3.is_some() {
            return Err(field_error("nsfe_number", "Os dados da NFS-e já foram registrados e não podem ser alterados."));
        }
        if number.is_none() && submitted_xml.is_none() {
            return Err(field_error("nsfe_number", "Informe os dados da NFS-e ou anexe o XML."));
        }
        let encrypted_xml = submitted_xml.as_deref().map(crypt::encrypt_string).transpose()?;
        tx.query("SELECT set_config('actaz.invoice_nsfe_write','on',true)").statement().await?;
        tx.query("UPDATE invoices SET nsfe_number=$1,nsfe_issued_on=$2::date,nsfe_xml_encrypted=$3 WHERE firm_id=$4 AND id=$5")
            .bind(number)
            .bind(issued_on)
            .bind(encrypted_xml)
            .bind(firm_id)
            .bind(invoice_id)
            .update()
            .await?;
        audit_tx(
            tx,
            firm_id,
            audit_user_id,
            "finance.invoice.nsfe_recorded",
            invoice_id,
            json!({"kind":"invoice"}),
        )
        .await?;
        Ok(true)
    })
    .await
}

pub fn is_well_formed_xml(value: &str) -> bool {
    use xmlparser::{ElementEnd, Token, Tokenizer};

    let mut stack = Vec::<String>::new();
    let mut pending_name: Option<String> = None;
    let mut attributes = std::collections::BTreeSet::<String>::new();
    let mut root_count = 0usize;
    for token in Tokenizer::from(value) {
        let Ok(token) = token else { return false };
        match token {
            Token::DtdStart { .. } | Token::EmptyDtd { .. } | Token::EntityDeclaration { .. } => return false,
            Token::ElementStart { prefix, local, .. } => {
                let name = if prefix.as_str().is_empty() {
                    local.as_str().to_owned()
                } else {
                    format!("{}:{}", prefix.as_str(), local.as_str())
                };
                pending_name = Some(name);
                attributes.clear();
            }
            Token::Attribute { prefix, local, .. } => {
                let name = if prefix.as_str().is_empty() {
                    local.as_str().to_owned()
                } else {
                    format!("{}:{}", prefix.as_str(), local.as_str())
                };
                if !attributes.insert(name) {
                    return false;
                }
            }
            Token::ElementEnd { end, .. } => match end {
                ElementEnd::Open => {
                    let Some(name) = pending_name.take() else { return false };
                    if stack.is_empty() {
                        root_count += 1;
                    }
                    stack.push(name);
                }
                ElementEnd::Empty => {
                    let Some(_) = pending_name.take() else { return false };
                    if stack.is_empty() {
                        root_count += 1;
                    }
                }
                ElementEnd::Close(prefix, local) => {
                    if pending_name.is_some() {
                        return false;
                    }
                    let name = if prefix.as_str().is_empty() {
                        local.as_str().to_owned()
                    } else {
                        format!("{}:{}", prefix.as_str(), local.as_str())
                    };
                    if stack.pop().as_deref() != Some(name.as_str()) {
                        return false;
                    }
                }
            },
            Token::Text { text } if stack.is_empty() && !text.as_str().trim().is_empty() => return false,
            Token::Cdata { .. } if stack.is_empty() => return false,
            _ => {}
        }
    }
    root_count == 1 && stack.is_empty() && pending_name.is_none()
}

pub async fn nsfe_xml(firm_id: i64, invoice_id: i64) -> laravel::Result<Option<String>> {
    // TODO(#59): move encrypted tax XML into the document vault.
    let value = db::query!("SELECT nsfe_xml_encrypted FROM invoices WHERE firm_id={firm_id} AND id={invoice_id} AND status IN ('emitida','cancelada')")
        .scalar::<Option<Encrypted<String>>>().await?.flatten();
    Ok(value.map(|value| value.as_str().to_owned()))
}

pub async fn update_iss_settings(
    firm_id: i64,
    iss_retention_bps: i32,
    iss_fixo: bool,
    audit_user_id: i64,
) -> laravel::Result<()> {
    if !(0..=10_000).contains(&iss_retention_bps) {
        return Err(field_error(
            "iss_retention_percent",
            "Informe uma alíquota entre 0% e 100%.",
        ));
    }
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        tx.query("UPDATE firms SET iss_retention_bps=$1,iss_fixo=$2,updated_at=now() WHERE id=$3")
            .bind(iss_retention_bps)
            .bind(iss_fixo)
            .bind(firm_id)
            .update()
            .await?;
        tx.query("INSERT INTO activity_log (firm_id,user_id,action,subject_type,subject_id,metadata,created_at) VALUES ($1,$2,'finance.invoice.iss_settings_updated','Firm',$3,$4,now())")
            .bind(firm_id)
            .bind(audit_user_id)
            .bind(firm_id)
            .bind(json!({"kind":"iss_retention"}))
            .insert()
            .await?;
        Ok(())
    })
    .await
}

pub async fn rotate_encrypted_text() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        tx.query("SELECT set_config('actaz.invoice_key_rotation','on',true)").statement().await?;
        let rows=tx.query("SELECT id,firm_id,free_text_encrypted FROM invoices WHERE free_text_encrypted IS NOT NULL ORDER BY id FOR UPDATE")
            .select_as::<StoredInvoiceText>().await?;
        let mut changed=0;
        for row in rows {
            if let Some(value)=row.free_text_encrypted && value.uses_previous_key() {
                let encrypted=crypt::encrypt_string(value.as_str())?;
                tx.query("UPDATE invoices SET free_text_encrypted=$1 WHERE firm_id=$2 AND id=$3")
                    .bind(encrypted).bind(row.firm_id).bind(row.id).update().await?;
                changed+=1;
            }
        }
        let cancellation_reasons=tx.query("SELECT id,firm_id,cancellation_reason_encrypted FROM invoices WHERE cancellation_reason_encrypted IS NOT NULL ORDER BY id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>)>().await?;
        for (invoice_id,invoice_firm_id,reason) in cancellation_reasons {
            if reason.uses_previous_key() {
                let encrypted=crypt::encrypt_string(reason.as_str())?;
                tx.query("UPDATE invoices SET cancellation_reason_encrypted=$1 WHERE firm_id=$2 AND id=$3")
                    .bind(encrypted).bind(invoice_firm_id).bind(invoice_id).update().await?;
                changed+=1;
            }
        }
        let items=tx.query("SELECT ii.id,ii.firm_id,ii.description FROM invoice_items ii ORDER BY ii.id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>)>().await?;
        for (item_id,item_firm_id,description) in items {
            if description.uses_previous_key() {
                let encrypted=crypt::encrypt_string(description.as_str())?;
                tx.query("UPDATE invoice_items SET description=$1 WHERE firm_id=$2 AND id=$3")
                    .bind(encrypted).bind(item_firm_id).bind(item_id).update().await?;
                changed+=1;
            }
        }
        let member_names=tx.query("SELECT id,firm_id,member_name_snapshot FROM invoice_items WHERE member_name_snapshot IS NOT NULL ORDER BY id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>)>().await?;
        for (item_id,item_firm_id,name) in member_names {
            if name.uses_previous_key() {
                let encrypted=crypt::encrypt_string(name.as_str())?;
                tx.query("UPDATE invoice_items SET member_name_snapshot=$1 WHERE firm_id=$2 AND id=$3")
                    .bind(encrypted).bind(item_firm_id).bind(item_id).update().await?;
                changed+=1;
            }
        }
        let descriptions=tx.query("SELECT id,firm_id,service_description FROM invoices WHERE service_description IS NOT NULL ORDER BY id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>)>().await?;
        for (invoice_id,invoice_firm_id,description) in descriptions {
            if description.uses_previous_key() {
                let encrypted=crypt::encrypt_string(description.as_str())?;
                tx.query("UPDATE invoices SET service_description=$1 WHERE firm_id=$2 AND id=$3")
                    .bind(encrypted).bind(invoice_firm_id).bind(invoice_id).update().await?;
                changed+=1;
            }
        }
        let xmls=tx.query("SELECT id,firm_id,nsfe_xml_encrypted FROM invoices WHERE nsfe_xml_encrypted IS NOT NULL ORDER BY id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>)>().await?;
        for (invoice_id,invoice_firm_id,xml) in xmls {
            if xml.uses_previous_key() {
                let encrypted=crypt::encrypt_string(xml.as_str())?;
                tx.query("UPDATE invoices SET nsfe_xml_encrypted=$1 WHERE firm_id=$2 AND id=$3")
                    .bind(encrypted).bind(invoice_firm_id).bind(invoice_id).update().await?;
                changed+=1;
            }
        }
        Ok(changed)
    }).await
}

fn valid_month(value: &str) -> bool {
    value.len() == 10
        && value.ends_with("-01")
        && value[..7]
            .chars()
            .enumerate()
            .all(|(i, c)| if i == 4 { c == '-' } else { c.is_ascii_digit() })
}
fn valid_date(value: &str) -> bool {
    value.len() == 10
        && value
            .chars()
            .enumerate()
            .all(|(i, c)| if i == 4 || i == 7 { c == '-' } else { c.is_ascii_digit() })
}
fn month_ref(value: &str) -> String {
    let mut parts = value.split('-');
    let year = parts.next().unwrap_or("0000");
    let month = parts.next().unwrap_or("01");
    format!("{month}/{year}")
}
async fn lock_firm(tx: &mut AnyTransaction<'_>, firm_id: i64) -> laravel::Result<()> {
    tx.query("SELECT id FROM firms WHERE id=$1 FOR UPDATE")
        .bind(firm_id)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))
        .map(|_| ())
}
async fn member_id(tx: &mut AnyTransaction<'_>, firm_id: i64, user_id: i64) -> laravel::Result<i64> {
    tx.query("SELECT id FROM firm_user WHERE firm_id=$1 AND user_id=$2 AND active=true")
        .bind(firm_id)
        .bind(user_id)
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))
}
async fn audit_tx(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    user_id: i64,
    action: &str,
    id: i64,
    metadata: serde_json::Value,
) -> laravel::Result<()> {
    tx.query("INSERT INTO activity_log (firm_id,user_id,action,subject_type,subject_id,metadata,created_at) VALUES ($1,$2,$3,'Invoice',$4,$5,now())")
        .bind(firm_id).bind(user_id).bind(action).bind(id).bind(metadata).insert().await?;
    Ok(())
}

async fn audit_contact_classification_tx(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    user_id: i64,
    contact_id: i64,
) -> laravel::Result<()> {
    tx.query("INSERT INTO activity_log (firm_id,user_id,action,subject_type,subject_id,metadata,created_at) VALUES ($1,$2,'finance.invoice.client_classified','Contact',$3,$4,now())")
        .bind(firm_id)
        .bind(user_id)
        .bind(contact_id)
        .bind(json!({"kind":"company_type"}))
        .insert()
        .await?;
    Ok(())
}
fn field_error(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field, message);
    errors.into()
}

#[cfg(test)]
mod tests {
    use super::calculate_withholding;

    #[test]
    fn invoice_tax_thresholds_and_cumulative_month_are_exact() {
        let calc =
            |gross, previous| calculate_withholding(gross, previous, 0, "sociedade", "lucro_presumido", true, 0, false);
        assert_eq!(calc(1_000_000, 0).irrf_cents, 15_000);
        assert_eq!(calc(1_000_000, 0).csrf_cents, 46_500);
        assert_eq!(
            1_000_000 - calc(1_000_000, 0).irrf_cents - calc(1_000_000, 0).csrf_cents,
            938_500
        );
        assert_eq!(calc(50_000, 0).irrf_cents, 0);
        assert_eq!(calc(50_000, 0).csrf_cents, 2_325);
        assert_eq!(calc(20_000, 0).irrf_cents, 0);
        assert_eq!(calc(20_000, 0).csrf_cents, 0);
        assert_eq!(calc(15_000, 15_000).csrf_cents, 1_395);
    }
}
