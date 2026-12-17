use crate::services::finance;
use laravel::crypt::{self};
use laravel::db::{self, Transaction};
use serde_json::json;

use super::{audit_tx, case_visible_to_tx, field_error, lock_firm, member_id, month_ref, valid_date, withholding_for};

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
    tx: &mut Transaction<'_>,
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
