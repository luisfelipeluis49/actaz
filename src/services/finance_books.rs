//! Budgeting, legal books, accountant exports and tax-document retention (#50).
use laravel::crypt::{self, Encrypted};
use laravel::db::{self, AnyTransaction, FromRow};
use laravel::time::civil::Date;
use serde::Serialize;
use serde_json::json;
use std::str::FromStr;

use crate::models::{LegalCase, SealedCaseView};
use crate::services::client_funds::ClientFundSubledgerBalance;

#[derive(Debug, Serialize, FromRow)]
pub struct BudgetSummary {
    pub id: i64,
    pub year: i16,
}

#[derive(Debug, Serialize, FromRow)]
pub struct BudgetLine {
    pub id: i64,
    pub category_id: i64,
    pub category_name: String,
    pub month: i16,
    pub planned_cents: String,
    pub actual_cents: String,
    pub variance_cents: String,
    pub variance_bps: Option<String>,
}

#[derive(Debug, Serialize, FromRow)]
pub struct BasisRow {
    pub month: String,
    pub direction: String,
    pub total_cents: String,
}

#[derive(Debug, Serialize, FromRow)]
pub struct WithholdingRow {
    pub month: String,
    pub payer: String,
    pub payer_id: i64,
    pub payer_document_masked: String,
    pub invoice_number: String,
    pub irrf_cents: String,
    pub csrf_cents: String,
    pub iss_cents: String,
    pub total_cents: String,
}

#[derive(Debug, Serialize, FromRow)]
pub struct WithholdingTotalRow {
    pub month: String,
    pub payer: String,
    pub payer_id: i64,
    pub payer_document_masked: String,
    pub total_cents: String,
}

#[derive(Debug, Serialize, FromRow)]
pub struct AutonomoRow {
    pub month: String,
    pub payer_type: String,
    pub direction: String,
    pub total_cents: String,
}

#[derive(Debug, Serialize, FromRow)]
pub struct RetentionClientRow {
    pub contact_id: i64,
    pub client_name: String,
    pub last_billing_or_payment_on: Option<String>,
    pub contract_mandate_ended_on: Option<String>,
    pub retention_ends_on: Option<String>,
    pub tax_document_masked: Option<String>,
}

#[derive(FromRow)]
struct RetentionClientData {
    contact_id: i64,
    client_name: String,
    last_billing_or_payment_on: Option<String>,
    contract_mandate_ended_on: Option<String>,
    retention_ends_on: Option<String>,
    tax_document_encrypted: Option<Encrypted<String>>,
}

#[derive(FromRow)]
struct ExportLedgerRow {
    id: i64,
    account_id: i64,
    reverses_entry_id: Option<i64>,
    occurred_on: String,
    competence_month: String,
    direction: String,
    amount_cents: i64,
    category: String,
    case_reference: Option<String>,
    sealed: bool,
    case_id: Option<i64>,
    description: Encrypted<String>,
}

#[derive(FromRow)]
struct ExportTitleRow {
    id: i64,
    kind: String,
    category: String,
    document_number: Option<String>,
    issued_on: String,
    due_on: String,
    competence_month: String,
    amount_cents: i64,
    paid_cents: i64,
    status: String,
    sealed: bool,
    case_id: Option<i64>,
    description: Encrypted<String>,
}

#[derive(Debug, Serialize)]
pub struct BooksReport {
    pub legal_form: String,
    pub recognition: String,
    pub cash_book: Vec<crate::services::finance::BookRow>,
    pub cash_basis: Vec<BasisRow>,
    pub accrual_basis: Vec<BasisRow>,
    pub withholding: Vec<WithholdingRow>,
    pub withholding_totals: Vec<WithholdingTotalRow>,
    pub autonomo: Vec<AutonomoRow>,
    pub autonomo_year_summary: Vec<AutonomoRow>,
    pub personal_expenses_cents: String,
    pub third_party_subledger: Vec<ClientFundSubledgerBalance>,
}

pub async fn budgets(firm_id: i64) -> laravel::Result<Vec<BudgetSummary>> {
    db::query!("SELECT id, year FROM finance_budgets WHERE firm_id={firm_id} ORDER BY year DESC")
        .select_as::<BudgetSummary>()
        .await
}

pub async fn budget_lines(firm_id: i64, year: i16) -> laravel::Result<Vec<BudgetLine>> {
    db::query!(
        "WITH budget AS (
            SELECT id FROM finance_budgets WHERE firm_id={firm_id} AND year={year}
         ), actuals AS (
            SELECT c.id AS category_id,
                   EXTRACT(MONTH FROM CASE WHEN f.revenue_recognition='caixa' THEN e.occurred_on ELSE e.competence_month END)::smallint AS month,
                   sum(CASE
                     WHEN c.nature IN ('despesa','retirada_socio') THEN CASE WHEN e.direction='saida' THEN e.amount_cents ELSE -e.amount_cents END
                     ELSE CASE WHEN e.direction='entrada' THEN e.amount_cents ELSE -e.amount_cents END
                   END)::bigint AS actual
            FROM finance_entries e JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id
            JOIN firms f ON f.id=e.firm_id
            WHERE e.firm_id={firm_id}
              AND (CASE WHEN f.revenue_recognition='caixa' THEN e.occurred_on ELSE e.competence_month END) >= make_date({year}::int,1,1)
              AND (CASE WHEN f.revenue_recognition='caixa' THEN e.occurred_on ELSE e.competence_month END) < make_date({year}::int+1,1,1)
              AND c.nature NOT IN ('transferencia','passivo_terceiros','despesa_pessoal')
            GROUP BY c.id, EXTRACT(MONTH FROM CASE WHEN f.revenue_recognition='caixa' THEN e.occurred_on ELSE e.competence_month END)
         ), row_keys AS (
            SELECT category_id,month FROM actuals
            UNION
            SELECT l.category_id,l.month FROM finance_budget_lines l JOIN budget b ON b.id=l.budget_id
              WHERE l.firm_id={firm_id}
         )
         SELECT COALESCE(l.id,0)::bigint AS id,k.category_id,c.name AS category_name,k.month,COALESCE(l.planned_cents,0)::text AS planned_cents,
            COALESCE(a.actual,0)::text AS actual_cents,
            (COALESCE(a.actual,0)-COALESCE(l.planned_cents,0))::text AS variance_cents,
            CASE WHEN COALESCE(l.planned_cents,0)=0 THEN NULL ELSE (((COALESCE(a.actual,0)-l.planned_cents)::numeric * 10000 /
              l.planned_cents)::bigint)::text END AS variance_bps
         FROM row_keys k JOIN finance_categories c ON c.firm_id={firm_id} AND c.id=k.category_id
         LEFT JOIN budget b ON TRUE
         LEFT JOIN finance_budget_lines l ON l.firm_id={firm_id} AND l.budget_id=b.id AND l.category_id=k.category_id AND l.month=k.month
         LEFT JOIN actuals a ON a.category_id=k.category_id AND a.month=k.month ORDER BY k.month,c.name,c.id"
    )
    .select_as::<BudgetLine>()
    .await
}

pub async fn personal_expenses(firm_id: i64, year: i16) -> laravel::Result<String> {
    db::query!(
        "SELECT COALESCE(sum(CASE WHEN e.direction='saida' THEN e.amount_cents ELSE -e.amount_cents END),0)::text FROM finance_entries e
         JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id
         JOIN firms f ON f.id=e.firm_id
         WHERE e.firm_id={firm_id} AND c.nature='despesa_pessoal'
          AND (CASE WHEN f.revenue_recognition='caixa' THEN e.occurred_on ELSE e.competence_month END) >= make_date({year}::int,1,1)
          AND (CASE WHEN f.revenue_recognition='caixa' THEN e.occurred_on ELSE e.competence_month END) < make_date({year}::int+1,1,1)"
    ).scalar::<String>().await.map(|value|value.unwrap_or_else(||"0".to_owned()))
}

pub async fn save_budget(
    firm_id: i64,
    year: i16,
    lines: &[(i64, i16, i64)],
    created_by: i64,
    audit_user_id: i64,
) -> laravel::Result<i64> {
    if !(1900..=2200).contains(&year)
        || lines
            .iter()
            .any(|(_, month, cents)| !(1..=12).contains(month) || *cents < 0)
    {
        return Err(laravel::abort(422));
    }
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        let budget_id = if let Some(id) = tx
            .query("SELECT id FROM finance_budgets WHERE firm_id=$1 AND year=$2 FOR UPDATE")
            .bind(firm_id)
            .bind(year)
            .scalar::<i64>()
            .await?
        {
            id
        } else {
            tx.query("INSERT INTO finance_budgets (firm_id,year,created_by) VALUES ($1,$2,$3) RETURNING id")
                .bind(firm_id)
                .bind(year)
                .bind(created_by)
                .scalar::<i64>()
                .await?
                .ok_or_else(|| laravel::abort(500))?
        };
        tx.query("UPDATE finance_budgets SET updated_at=now() WHERE firm_id=$1 AND id=$2")
            .bind(firm_id)
            .bind(budget_id)
            .update()
            .await?;
        for (category_id, month, cents) in lines {
            let category = tx
                .query("SELECT nature FROM finance_categories WHERE firm_id=$1 AND id=$2 FOR SHARE")
                .bind(firm_id)
                .bind(category_id)
                .scalar::<String>()
                .await?
                .ok_or_else(|| laravel::abort(404))?;
            if matches!(
                category.as_str(),
                "transferencia" | "passivo_terceiros" | "despesa_pessoal"
            ) {
                return Err(laravel::abort(422));
            }
            tx.query(
                "INSERT INTO finance_budget_lines (firm_id,budget_id,category_id,month,planned_cents)
                VALUES ($1,$2,$3,$4,$5) ON CONFLICT (firm_id,budget_id,category_id,month)
                DO UPDATE SET planned_cents=EXCLUDED.planned_cents",
            )
            .bind(firm_id)
            .bind(budget_id)
            .bind(category_id)
            .bind(month)
            .bind(cents)
            .insert()
            .await?;
        }
        audit_tx(
            tx,
            firm_id,
            audit_user_id,
            "finance.budget.saved",
            "FinanceBudget",
            budget_id,
            json!({"kind":"budget","line_count":lines.len()}),
        )
        .await?;
        Ok(budget_id)
    })
    .await
}

pub async fn copy_budget(
    firm_id: i64,
    from_year: i16,
    to_year: i16,
    adjustment_bps: i32,
    created_by: i64,
    audit_user_id: i64,
) -> laravel::Result<i64> {
    if from_year == to_year
        || !(1900..=2200).contains(&from_year)
        || !(1900..=2200).contains(&to_year)
        || !(-10_000..=100_000).contains(&adjustment_bps)
    {
        return Err(laravel::abort(422));
    }
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        let source = tx.query("SELECT id FROM finance_budgets WHERE firm_id=$1 AND year=$2 FOR SHARE")
            .bind(firm_id).bind(from_year).scalar::<i64>().await?.ok_or_else(|| laravel::abort(404))?;
        if tx.query("SELECT EXISTS(SELECT 1 FROM finance_budgets WHERE firm_id=$1 AND year=$2)")
            .bind(firm_id).bind(to_year).scalar::<bool>().await?.unwrap_or(false) {
            return Err(laravel::abort(422));
        }
        let target = tx.query("INSERT INTO finance_budgets (firm_id,year,created_by) VALUES ($1,$2,$3) RETURNING id")
            .bind(firm_id).bind(to_year).bind(created_by).scalar::<i64>().await?;
        let target = target.ok_or_else(|| laravel::abort(500))?;
        let lines = tx.query("SELECT category_id,month,planned_cents FROM finance_budget_lines WHERE firm_id=$1 AND budget_id=$2 ORDER BY category_id,month")
            .bind(firm_id).bind(source).select_as::<(i64,i16,i64)>().await?;
        for (category_id, month, planned) in lines {
            let numerator = i128::from(planned) * (10_000 + i128::from(adjustment_bps));
            let adjusted = (numerator + 5_000) / 10_000;
            let adjusted = i64::try_from(adjusted).map_err(|_| laravel::abort(422))?;
            tx.query("INSERT INTO finance_budget_lines (firm_id,budget_id,category_id,month,planned_cents) VALUES ($1,$2,$3,$4,$5)")
                .bind(firm_id).bind(target).bind(category_id).bind(month).bind(adjusted).insert().await?;
        }
        audit_tx(tx, firm_id, audit_user_id, "finance.budget.copied", "FinanceBudget", target,
            json!({"kind":"budget_copy","from_year":from_year,"to_year":to_year})).await?;
        Ok(target)
    }).await
}

pub async fn books_report(firm_id: i64, user_id: i64, from: &str, until: &str) -> laravel::Result<BooksReport> {
    let fiscal = db::query!("SELECT legal_form,revenue_recognition FROM firms WHERE id={firm_id}")
        .select_one_as::<(String, String)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let cash_book = crate::services::finance::book(firm_id, from, until).await?;
    let (cash_basis, accrual_basis) = if fiscal.0 == "autonomo_pf" {
        (Vec::new(), Vec::new())
    } else {
        (
            basis_rows(firm_id, from, until, "cash").await?,
            basis_rows(firm_id, from, until, "accrual").await?,
        )
    };
    let withholding = db::query!(
        "SELECT to_char(i.issued_on,'YYYY-MM') AS month,c.name AS payer,c.id AS payer_id,
         COALESCE((SELECT '••••' || right(d.cnpj,4) FROM domicilio_clients d WHERE d.firm_id=c.firm_id AND d.contact_id=c.id LIMIT 1),'não informado') AS payer_document_masked,
         COALESCE(i.invoice_number,'') AS invoice_number,i.irrf_cents::text AS irrf_cents,
         i.csrf_cents::text AS csrf_cents,i.iss_cents::text AS iss_cents,
         (i.irrf_cents+i.csrf_cents+i.iss_cents)::text AS total_cents
         FROM invoices i JOIN contacts c ON c.firm_id=i.firm_id AND c.id=i.client_contact_id
         WHERE i.firm_id={firm_id} AND i.status='emitida' AND i.issued_on >= ({from}||'-01')::date
          AND i.issued_on < (({until}||'-01')::date + interval '1 month')
          AND (i.irrf_cents+i.csrf_cents+i.iss_cents)>0 ORDER BY i.issued_on,c.id,i.invoice_number"
    ).select_as::<WithholdingRow>().await?;
    let withholding_totals = db::query!(
        "SELECT to_char(i.issued_on,'YYYY-MM') AS month,c.name AS payer,c.id AS payer_id,
         COALESCE((SELECT '••••' || right(d.cnpj,4) FROM domicilio_clients d WHERE d.firm_id=c.firm_id AND d.contact_id=c.id LIMIT 1),'não informado') AS payer_document_masked,
         sum(i.irrf_cents+i.csrf_cents+i.iss_cents)::text AS total_cents
         FROM invoices i JOIN contacts c ON c.firm_id=i.firm_id AND c.id=i.client_contact_id
         WHERE i.firm_id={firm_id} AND i.status='emitida' AND i.issued_on >= ({from}||'-01')::date
          AND i.issued_on < (({until}||'-01')::date + interval '1 month')
          AND (i.irrf_cents+i.csrf_cents+i.iss_cents)>0 GROUP BY 1,c.id,c.name,c.firm_id ORDER BY 1,c.id"
    ).select_as::<WithholdingTotalRow>().await?;
    let autonomo = if fiscal.0 == "autonomo_pf" {
        autonomo_rows(firm_id, from, until).await?
    } else {
        Vec::new()
    };
    let autonomo_year_summary = if fiscal.0 == "autonomo_pf" {
        autonomo_summary(&autonomo)
    } else {
        Vec::new()
    };
    let personal_expenses_cents = db::query!(
        "SELECT COALESCE(sum(CASE WHEN e.direction='saida' THEN e.amount_cents ELSE -e.amount_cents END),0)::text FROM finance_entries e JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id
        WHERE e.firm_id={firm_id} AND c.nature='despesa_pessoal' AND e.occurred_on >= ({from}||'-01')::date
          AND e.occurred_on < (({until}||'-01')::date + interval '1 month')"
    ).scalar::<String>().await?.unwrap_or_else(|| "0".to_owned());
    let third_party_subledger = visible_client_fund_subledger(firm_id, user_id).await?;
    Ok(BooksReport {
        legal_form: fiscal.0,
        recognition: fiscal.1,
        cash_book,
        cash_basis,
        accrual_basis,
        withholding,
        withholding_totals,
        autonomo,
        autonomo_year_summary,
        personal_expenses_cents,
        third_party_subledger,
    })
}

/// Keep the liability subledger case-aware for the books page and accountant export.
/// Inaccessible case balances are combined so their clients, case count and individual amounts stay hidden.
async fn visible_client_fund_subledger(firm_id: i64, user_id: i64) -> laravel::Result<Vec<ClientFundSubledgerBalance>> {
    let mut visible = Vec::new();
    let mut restricted_balance = 0_i128;
    let mut restricted_receipt_count = 0_i64;
    for mut row in crate::services::client_funds::client_fund_subledger(firm_id).await? {
        if let Some(case_id) = row.legal_case_id {
            if !LegalCase::can_view_id(user_id, firm_id, Some(case_id)).await? {
                restricted_balance += row.balance_cents.parse::<i128>().map_err(|_| laravel::abort(500))?;
                restricted_receipt_count += row.receipt_count;
                continue;
            }
            if row.sealed {
                let case = LegalCase::find_visible(user_id, firm_id, case_id).await?;
                SealedCaseView::record(user_id, &case, "finance_books_client_fund_subledger").await?;
                row.case_reference = Some("Processo restrito".to_owned());
            }
        }
        visible.push(row);
    }
    if restricted_balance != 0 {
        visible.push(ClientFundSubledgerBalance {
            contact_id: None,
            client_name: "Processo restrito".to_owned(),
            legal_case_id: None,
            sealed: true,
            case_reference: Some("Processo restrito".to_owned()),
            receipt_count: restricted_receipt_count,
            balance_cents: restricted_balance.to_string(),
        });
    }
    Ok(visible)
}

async fn basis_rows(firm_id: i64, from: &str, until: &str, basis: &str) -> laravel::Result<Vec<BasisRow>> {
    if basis == "cash" {
        db::query!(
            "SELECT to_char(e.occurred_on,'YYYY-MM') AS month,e.direction,sum(e.amount_cents)::text AS total_cents
             FROM finance_entries e JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id
             WHERE e.firm_id={firm_id} AND e.occurred_on >= ({from}||'-01')::date AND e.occurred_on < (({until}||'-01')::date + interval '1 month')
              AND c.nature NOT IN ('transferencia','passivo_terceiros','despesa_pessoal') GROUP BY 1,2 ORDER BY 1,2"
        ).select_as::<BasisRow>().await
    } else {
        db::query!(
            "WITH recognized AS (
               SELECT e.competence_month AS month,e.direction,e.amount_cents
               FROM finance_entries e JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id
               WHERE e.firm_id={firm_id} AND e.competence_month >= ({from}||'-01')::date AND e.competence_month < (({until}||'-01')::date + interval '1 month')
                 AND c.nature NOT IN ('transferencia','passivo_terceiros','despesa_pessoal')
                 AND NOT EXISTS (SELECT 1 FROM finance_title_settlements s WHERE s.firm_id=e.firm_id AND (s.entry_id=e.id OR s.reversed_by_entry_id=e.id))
               UNION ALL
               SELECT i.competence_month,'entrada',i.gross_cents FROM invoices i
               WHERE i.firm_id={firm_id} AND i.status='emitida' AND i.competence_month >= ({from}||'-01')::date
                 AND i.competence_month < (({until}||'-01')::date + interval '1 month')
               UNION ALL
               SELECT t.competence_month,CASE t.kind WHEN 'receber' THEN 'entrada' ELSE 'saida' END,t.amount_cents
               FROM finance_titles t WHERE t.firm_id={firm_id} AND t.status<>'cancelado'
                 AND t.competence_month >= ({from}||'-01')::date AND t.competence_month < (({until}||'-01')::date + interval '1 month')
                 AND NOT EXISTS (SELECT 1 FROM invoices i WHERE i.firm_id=t.firm_id AND i.receivable_title_id=t.id AND i.status='emitida')
             ) SELECT to_char(month,'YYYY-MM') AS month,direction,sum(amount_cents)::text AS total_cents
               FROM recognized GROUP BY 1,2 ORDER BY 1,2"
        ).select_as::<BasisRow>().await
    }
}

async fn autonomo_rows(firm_id: i64, from: &str, until: &str) -> laravel::Result<Vec<AutonomoRow>> {
    db::query!(
        "SELECT to_char(e.occurred_on,'YYYY-MM') AS month,
          CASE WHEN fc.nature='receita' THEN CASE WHEN c.id IS NULL OR c.tax_document_encrypted IS NULL THEN 'Não classificado'
             WHEN c.is_company THEN 'PJ' ELSE 'PF' END ELSE '—' END AS payer_type,
          CASE WHEN fc.nature='receita' THEN CASE WHEN e.direction='entrada' THEN 'entrada' ELSE 'saida' END
               ELSE CASE WHEN e.direction='saida' THEN 'saida' ELSE 'entrada' END END AS direction,
          sum(CASE
            WHEN (fc.nature='receita' AND e.direction='entrada') OR (fc.nature='despesa' AND e.direction='saida') THEN e.amount_cents
            ELSE -e.amount_cents END)::text AS total_cents
         FROM finance_entries e JOIN finance_categories fc ON fc.firm_id=e.firm_id AND fc.id=e.category_id
         LEFT JOIN finance_entry_links l ON l.firm_id=e.firm_id AND l.entry_id=COALESCE(e.reverses_entry_id,e.id)
         LEFT JOIN contacts c ON c.firm_id=l.firm_id AND c.id=l.contact_id
         WHERE e.firm_id={firm_id} AND e.occurred_on >= ({from}||'-01')::date AND e.occurred_on < (({until}||'-01')::date + interval '1 month')
           AND ((e.direction='entrada' AND fc.nature='receita') OR (e.direction='saida' AND fc.nature='despesa')
             OR (e.direction='saida' AND fc.nature='receita') OR (e.direction='entrada' AND fc.nature='despesa'))
         GROUP BY 1,2,3 ORDER BY 1,2,3"
    ).select_as::<AutonomoRow>().await
}

fn autonomo_summary(rows: &[AutonomoRow]) -> Vec<AutonomoRow> {
    let mut totals = std::collections::BTreeMap::<(String, String, String), i128>::new();
    for row in rows {
        *totals
            .entry((row.month[..4].to_owned(), row.payer_type.clone(), row.direction.clone()))
            .or_default() += row.total_cents.parse::<i128>().unwrap_or(0);
    }
    totals
        .into_iter()
        .map(|((month, payer_type, direction), amount)| AutonomoRow {
            month,
            payer_type,
            direction,
            total_cents: amount.to_string(),
        })
        .collect()
}

pub async fn retention_clients(firm_id: i64) -> laravel::Result<Vec<RetentionClientRow>> {
    let rows = db::query!(
        "WITH activity AS (
            SELECT i.client_contact_id AS contact_id, max(i.issued_on) AS last_on FROM invoices i
            WHERE i.firm_id={firm_id} AND i.status='emitida' GROUP BY i.client_contact_id
            UNION ALL
            SELECT l.contact_id,max(s.paid_on) FROM finance_title_settlements s
            JOIN finance_title_links l ON l.firm_id=s.firm_id AND l.title_id=s.title_id
            WHERE s.firm_id={firm_id} AND l.contact_id IS NOT NULL GROUP BY l.contact_id
            UNION ALL
            SELECT l.contact_id,max(e.occurred_on) FROM finance_entry_links l
            JOIN finance_entries e ON e.firm_id=l.firm_id AND (e.id=l.entry_id OR e.reverses_entry_id=l.entry_id)
            WHERE l.firm_id={firm_id} AND l.contact_id IS NOT NULL GROUP BY l.contact_id
         ), last_activity AS (
            SELECT contact_id,max(last_on) AS last_on FROM activity GROUP BY contact_id
         )
         SELECT c.id AS contact_id,c.name AS client_name,la.last_on::text AS last_billing_or_payment_on,
           c.contract_mandate_ended_on::text AS contract_mandate_ended_on,
           GREATEST(CASE WHEN la.last_on IS NULL THEN NULL ELSE (make_date(extract(year from la.last_on)::int+6,1,1)-1)::date END,
                    CASE WHEN c.contract_mandate_ended_on IS NULL THEN NULL ELSE (c.contract_mandate_ended_on+interval '5 years')::date END)::text AS retention_ends_on,
           c.tax_document_encrypted
         FROM contacts c LEFT JOIN last_activity la ON la.contact_id=c.id
         WHERE c.firm_id={firm_id} AND c.contact_type='client' ORDER BY c.name,c.id"
    ).select_as::<RetentionClientData>().await?;
    Ok(rows
        .into_iter()
        .map(|row| RetentionClientRow {
            contact_id: row.contact_id,
            client_name: row.client_name,
            last_billing_or_payment_on: row.last_billing_or_payment_on,
            contract_mandate_ended_on: row.contract_mandate_ended_on,
            retention_ends_on: row.retention_ends_on,
            tax_document_masked: row.tax_document_encrypted.map(|value| masked_document(value.as_str())),
        })
        .collect())
}

pub async fn update_client_retention(
    firm_id: i64,
    contact_id: i64,
    ended_on: Option<&str>,
    tax_document: Option<&str>,
    user_id: i64,
) -> laravel::Result<()> {
    let ended_on = ended_on
        .filter(|value| !value.trim().is_empty())
        .map(|value| Date::from_str(value).map_err(|_| laravel::abort(422)))
        .transpose()?;
    let document = tax_document
        .filter(|value| !value.trim().is_empty())
        .map(|value| value.chars().filter(|c| c.is_ascii_digit()).collect::<String>());
    let encrypted_document = if let Some(document) = document.as_deref() {
        if document.len() != 11 && document.len() != 14 {
            return Err(laravel::abort(422));
        }
        Some(crypt::encrypt_string(document)?)
    } else {
        None
    };
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        let is_company = tx.query("SELECT is_company FROM contacts WHERE firm_id=$1 AND id=$2 AND contact_type='client' FOR UPDATE")
            .bind(firm_id).bind(contact_id).scalar::<bool>().await?.ok_or_else(|| laravel::abort(404))?;
        if let Some(document) = document.as_deref()
            && ((is_company && document.len()!=14) || (!is_company && document.len()!=11))
        {
            return Err(laravel::abort(422));
        }
        tx.query("UPDATE contacts SET contract_mandate_ended_on=$1::date,tax_document_encrypted=COALESCE($2,tax_document_encrypted),updated_at=now() WHERE firm_id=$3 AND id=$4")
            .bind(ended_on.map(|value| value.to_string())).bind(encrypted_document).bind(firm_id).bind(contact_id).update().await?;
        audit_tx(tx, firm_id, user_id, "finance.retention.client_updated", "Contact", contact_id,
            json!({"kind":"client_retention"})).await
    }).await
}

fn masked_document(document: &str) -> String {
    format!(
        "••••{}",
        document
            .chars()
            .rev()
            .take(4)
            .collect::<String>()
            .chars()
            .rev()
            .collect::<String>()
    )
}

pub async fn accountant_csv(
    firm_id: i64,
    user_id: i64,
    kind: &str,
    from: &str,
    until: &str,
) -> laravel::Result<String> {
    let mut csv = String::new();
    match kind {
        "ledger" => {
            csv.push_str("id,conta_id,estorna_lancamento_id,data_movimento,competencia,direcao,valor_centavos,categoria,processo,descricao\r\n");
            let rows = db::query!(
                "SELECT e.id,e.account_id,e.reverses_entry_id,e.occurred_on::text AS occurred_on,e.competence_month::text AS competence_month,e.direction,e.amount_cents,
                  c.name AS category,COALESCE(CASE WHEN lc.is_sealed THEN 'Processo restrito' ELSE COALESCE(lc.case_number,lc.title) END,'') AS case_reference,
                  COALESCE(lc.is_sealed,false) AS sealed,lc.id AS case_id,e.description
                 FROM finance_entries e JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id
                 LEFT JOIN finance_entry_links l ON l.firm_id=e.firm_id AND l.entry_id=COALESCE(e.reverses_entry_id,e.id)
                 LEFT JOIN legal_cases lc ON lc.firm_id=l.firm_id AND lc.id=l.legal_case_id
                 WHERE e.firm_id={firm_id} AND e.occurred_on >= ({from}||'-01')::date
                   AND e.occurred_on < (({until}||'-01')::date+interval '1 month') ORDER BY e.occurred_on,e.id"
            ).select_as::<ExportLedgerRow>().await?;
            for row in rows {
                let visible = LegalCase::can_view_id(user_id, firm_id, row.case_id).await?;
                let restricted = row.sealed || !visible;
                let description = if restricted { "Processo restrito" } else { row.description.as_str() };
                let case_reference = if restricted { "Processo restrito".to_owned() } else { row.case_reference.unwrap_or_default() };
                csv.push_str(&format!("{},{},{},{},{},{},{},{},{},{}\r\n", row.id, row.account_id,
                    row.reverses_entry_id.map(|id|id.to_string()).unwrap_or_default(),row.occurred_on,row.competence_month,
                    csv_text(&row.direction),row.amount_cents,csv_text(&row.category),csv_text(&case_reference),csv_text(description)));
            }
        }
        "accounts" => {
            csv.push_str("id,tipo,nome,aberta_em,saldo_inicial_centavos,saldo_atual_centavos,ativa,entradas_periodo_centavos,saidas_periodo_centavos\r\n");
            let rows = db::query!("SELECT a.id,a.kind,a.name,a.opened_on::text,a.opening_balance_cents,b.balance_cents,a.active,
                COALESCE(sum(e.amount_cents) FILTER (WHERE e.direction='entrada' AND e.occurred_on >= ({from}||'-01')::date AND e.occurred_on < (({until}||'-01')::date+interval '1 month')),0)::bigint AS period_inflows,
                COALESCE(sum(e.amount_cents) FILTER (WHERE e.direction='saida' AND e.occurred_on >= ({from}||'-01')::date AND e.occurred_on < (({until}||'-01')::date+interval '1 month')),0)::bigint AS period_outflows
                FROM finance_accounts a JOIN finance_account_balances b ON b.firm_id=a.firm_id AND b.account_id=a.id
                LEFT JOIN finance_entries e ON e.firm_id=a.firm_id AND e.account_id=a.id
                WHERE a.firm_id={firm_id} GROUP BY a.id,b.balance_cents ORDER BY a.id")
                .select_as::<(i64,String,String,String,i64,i64,bool,i64,i64)>().await?;
            for (id,kind,name,opened,opening,balance,active,inflows,outflows) in rows {
                csv.push_str(&format!("{},{},{},{},{},{},{},{},{}\r\n",id,csv_text(&kind),csv_text(&name),opened,opening,balance,active,inflows,outflows));
            }
        }
        "categories" => {
            csv.push_str("id,codigo,nome,natureza,ativa\r\n");
            let rows = db::query!("SELECT id,code,name,nature,active FROM finance_categories WHERE firm_id={firm_id} ORDER BY id")
                .select_as::<(i64,String,String,String,bool)>().await?;
            for (id,code,name,nature,active) in rows { csv.push_str(&format!("{},{},{},{},{}\r\n",id,csv_text(&code),csv_text(&name),csv_text(&nature),active)); }
        }
        "titles" => {
            csv.push_str("id,tipo,categoria,numero_documento,emissao,vencimento,competencia,valor_centavos,liquidado_centavos,status,descricao\r\n");
            let rows = db::query!(
                "SELECT t.id,t.kind,c.name AS category,t.document_number,t.issued_on::text AS issued_on,t.due_on::text AS due_on,
                 t.competence_month::text AS competence_month,t.amount_cents,
                 COALESCE((SELECT sum(s.principal_cents) FROM finance_title_settlements s WHERE s.firm_id=t.firm_id AND s.title_id=t.id AND s.reversed_by_entry_id IS NULL),0)::bigint AS paid_cents,
                 t.status,COALESCE(lc.is_sealed,false) AS sealed,lc.id AS case_id,t.description
                 FROM finance_titles t JOIN finance_categories c ON c.firm_id=t.firm_id AND c.id=t.category_id
                 LEFT JOIN finance_title_links l ON l.firm_id=t.firm_id AND l.title_id=t.id
                 LEFT JOIN legal_cases lc ON lc.firm_id=l.firm_id AND lc.id=l.legal_case_id
                 WHERE t.firm_id={firm_id} AND t.issued_on >= ({from}||'-01')::date AND t.issued_on < (({until}||'-01')::date+interval '1 month')
                 ORDER BY t.issued_on,t.id"
            ).select_as::<ExportTitleRow>().await?;
            for row in rows {
                let visible = LegalCase::can_view_id(user_id, firm_id, row.case_id).await?;
                let restricted = row.sealed || !visible;
                let description = if restricted { "Processo restrito" } else { row.description.as_str() };
                let document_number = if restricted { "" } else { row.document_number.as_deref().unwrap_or("") };
                csv.push_str(&format!("{},{},{},{},{},{},{},{},{},{},{}\r\n",row.id,csv_text(&row.kind),csv_text(&row.category),
                    csv_text(document_number),row.issued_on,row.due_on,row.competence_month,row.amount_cents,row.paid_cents,
                    csv_text(&row.status),csv_text(description)));
            }
        }
        "settlements" => {
            csv.push_str("id,titulo_id,entrada_livro_id,data_pagamento,principal_centavos,acrescimo_centavos,desconto_centavos,estornada\r\n");
            let rows = db::query!(
                "SELECT s.id,s.title_id,s.entry_id,s.paid_on::text AS paid_on,s.principal_cents,s.acrescimo_cents,s.desconto_cents,s.reversed_by_entry_id IS NOT NULL
                 FROM finance_title_settlements s WHERE s.firm_id={firm_id} AND s.paid_on >= ({from}||'-01')::date
                   AND s.paid_on < (({until}||'-01')::date+interval '1 month') ORDER BY s.paid_on,s.id"
            ).select_as::<(i64,i64,i64,String,i64,i64,i64,bool)>().await?;
            for r in rows { csv.push_str(&format!("{},{},{},{},{},{},{},{}\r\n",r.0,r.1,r.2,r.3,r.4,r.5,r.6,r.7)); }
        }
        "invoices" | "withholding" => {
            csv.push_str("id,numero,status,cliente,emissao,competencia,bruto_centavos,irrf_centavos,csrf_centavos,iss_centavos,liquido_centavos\r\n");
            let withholding_only=kind=="withholding";
            let rows = db::query!(
                "SELECT i.id,COALESCE(i.invoice_number,''),i.status,c.name,i.issued_on::text AS issued_on,i.competence_month::text AS competence,
                 i.gross_cents,i.irrf_cents,i.csrf_cents,i.iss_cents,i.net_cents FROM invoices i
                 JOIN contacts c ON c.firm_id=i.firm_id AND c.id=i.client_contact_id
                 WHERE i.firm_id={firm_id} AND i.status IN ('emitida','cancelada') AND i.issued_on >= ({from}||'-01')::date
                  AND i.issued_on < (({until}||'-01')::date+interval '1 month')
                  AND (NOT {withholding_only} OR (i.status='emitida' AND i.irrf_cents+i.csrf_cents+i.iss_cents>0)) ORDER BY i.issued_on,i.id"
            ).select_as::<(i64,String,String,String,Option<String>,String,i64,i64,i64,i64,i64)>().await?;
            for r in rows { csv.push_str(&format!("{},{},{},{},{},{},{},{},{},{},{}\r\n",r.0,csv_text(&r.1),csv_text(&r.2),csv_text(&r.3),
                r.4.unwrap_or_default(),r.5,r.6,r.7,r.8,r.9,r.10)); }
        }
        "expenses" => {
            csv.push_str("id,data,categoria,valor_centavos,status,referencia_comprovantes\r\n");
            let rows = db::query!(
                "SELECT e.id,e.incurred_on::text AS incurred_on,c.name,e.amount_cents,e.status,
                   count(r.id)::bigint AS receipt_count FROM case_expenses e
                 JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id
                 LEFT JOIN case_expense_receipts r ON r.firm_id=e.firm_id AND r.expense_id=e.id
                 WHERE e.firm_id={firm_id} AND e.incurred_on >= ({from}||'-01')::date
                  AND e.incurred_on < (({until}||'-01')::date+interval '1 month') GROUP BY e.id,c.name ORDER BY e.incurred_on,e.id"
            ).select_as::<(i64,String,String,i64,String,i64)>().await?;
            for r in rows { csv.push_str(&format!("{},{},{},{},{},{}\r\n",r.0,r.1,csv_text(&r.2),r.3,csv_text(&r.4),csv_text(&format!("case_expense_receipts:{}",r.5)))); }
        }
        "budget_actual" => {
            csv.push_str("ano,base_reconhecimento,categoria,mes,planejado_centavos,realizado_centavos,variacao_centavos,variacao_bps\r\n");
            let first_year = from.get(..4).and_then(|y| y.parse::<i16>().ok()).ok_or_else(|| laravel::abort(422))?;
            let last_year = until.get(..4).and_then(|y| y.parse::<i16>().ok()).ok_or_else(|| laravel::abort(422))?;
            let recognition = db::query!("SELECT revenue_recognition FROM firms WHERE id={firm_id}")
                .scalar::<String>().await?.ok_or_else(|| laravel::abort(404))?;
            for year in first_year..=last_year {
                for row in budget_lines(firm_id,year).await? {
                    let month=format!("{year:04}-{:02}",row.month);
                    if month.as_str()>=from && month.as_str()<=until {
                        csv.push_str(&format!("{year},{},{},{},{},{},{},{}\r\n",csv_text(&recognition),csv_text(&row.category_name),row.month,
                            row.planned_cents,row.actual_cents,row.variance_cents,row.variance_bps.unwrap_or_default()));
                    }
                }
            }
        }
        "third_party_subledger" => {
            csv.push_str("natureza,categoria,cliente,processo,recebimentos_abertos,saldo_centavos\r\n");
            for row in visible_client_fund_subledger(firm_id, user_id).await? {
                csv.push_str(&format!(
                    "passivo_terceiros,valores_terceiros,{},{},{},{}\r\n",
                    csv_text(&row.client_name),
                    csv_text(row.case_reference.as_deref().unwrap_or("")),
                    row.receipt_count,
                    row.balance_cents
                ));
            }
        }
        "readme" => return Ok("Exportação contábil ActaZ\r\n\r\nFormato: CSV UTF-8, separador vírgula e final de linha CRLF. Valores monetários são inteiros em centavos de BRL, sem separadores decimais. Datas usam ISO 8601 (AAAA-MM-DD); competências usam AAAA-MM. Campos textuais usam escape CSV e apóstrofo inicial para proteção contra fórmulas. Arquivos representam somente o período escolhido, exceto saldos iniciais e atuais das contas.\r\n\r\nledger.csv: id,conta_id,estorna_lancamento_id,data_movimento,competencia,direcao,valor_centavos,categoria,processo,descricao.\r\naccounts.csv: id,tipo,nome,aberta_em,saldo_inicial_centavos,saldo_atual_centavos,ativa,entradas_periodo_centavos,saidas_periodo_centavos. saldo_atual = saldo_inicial + entradas históricas - saídas históricas; os campos de período conciliam as linhas de ledger.csv pela conta.\r\ncategories.csv: id,codigo,nome,natureza,ativa.\r\ntitles.csv: id,tipo,categoria,numero_documento,emissao,vencimento,competencia,valor_centavos,liquidado_centavos,status,descricao.\r\nsettlements.csv: id,titulo_id,entrada_livro_id,data_pagamento,principal_centavos,acrescimo_centavos,desconto_centavos,estornada.\r\ninvoices.csv e withholding.csv: id,numero,status,cliente,emissao,competencia,bruto_centavos,irrf_centavos,csrf_centavos,iss_centavos,liquido_centavos. withholding.csv exclui notas canceladas e sem retenção.\r\nexpenses.csv: id,data,categoria,valor_centavos,status,referencia_comprovantes. Arquivos de comprovantes não são incluídos; exportamos somente referência e contagem.\r\nbudget_actual.csv: ano,base_reconhecimento,categoria,mes,planejado_centavos,realizado_centavos,variacao_centavos,variacao_bps. base_reconhecimento informa caixa ou competência conforme a configuração fiscal ativa.\r\nthird_party_subledger.csv: natureza,categoria,cliente,processo,recebimentos_abertos,saldo_centavos. Representa o saldo atual da obrigação em passivo_terceiros, independentemente do período selecionado; não é receita nem integra o Carnê-Leão.\r\nDescrições vinculadas a processos sigilosos são substituídas por Processo restrito.\r\n".to_owned()),
        _ => return Err(laravel::abort(404)),
    }
    Ok(csv)
}

pub async fn audit_export(firm_id: i64, kind: &str, from: &str, until: &str, user_id: i64) -> laravel::Result<()> {
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        audit_tx(
            tx,
            firm_id,
            user_id,
            "finance.accountant_export.downloaded",
            "FinanceExport",
            firm_id,
            json!({"kind":"accountant_export","file":kind,"from":from,"until":until}),
        )
        .await
    })
    .await
}

pub async fn tax_proceeding(firm_id: i64) -> laravel::Result<(bool, Option<String>)> {
    let (open, note) = db::query!(
        "SELECT finance_tax_proceeding_open,finance_tax_proceeding_note_encrypted FROM firms WHERE id={firm_id}"
    )
    .select_one_as::<(bool, Option<Encrypted<String>>)>()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    Ok((open, note.map(|value| value.as_str().to_owned())))
}

pub async fn set_tax_proceeding(firm_id: i64, open: bool, note: Option<&str>, user_id: i64) -> laravel::Result<()> {
    if open && note.is_none_or(|value| value.trim().is_empty() || value.chars().count() > 240) {
        return Err(laravel::abort(422));
    }
    let encrypted_note = if open {
        Some(crypt::encrypt_string(note.unwrap_or_default().trim())?)
    } else {
        None
    };
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        tx.query(
            "UPDATE firms SET finance_tax_proceeding_open=$1,finance_tax_proceeding_note_encrypted=$2,
          finance_tax_proceeding_updated_by=$3,updated_at=now() WHERE id=$4",
        )
        .bind(open)
        .bind(encrypted_note)
        .bind(user_id)
        .bind(firm_id)
        .update()
        .await?;
        audit_tx(
            tx,
            firm_id,
            user_id,
            "finance.retention.tax_proceeding_updated",
            "Firm",
            firm_id,
            json!({"kind":"tax_proceeding","open":open,"note_recorded":open}),
        )
        .await
    })
    .await
}

pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        let contacts = tx.query("SELECT id,firm_id,tax_document_encrypted FROM contacts WHERE tax_document_encrypted IS NOT NULL ORDER BY firm_id,id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>)>().await?;
        let mut client_documents = 0;
        for (id,firm_id,document) in contacts {
            if document.uses_previous_key() {
                tx.query("UPDATE contacts SET tax_document_encrypted=$1 WHERE firm_id=$2 AND id=$3")
                    .bind(crypt::encrypt_string(document.as_str())?).bind(firm_id).bind(id).update().await?;
                client_documents += 1;
            }
        }
        let rows = tx
            .query("SELECT id,finance_tax_proceeding_note_encrypted FROM firms WHERE finance_tax_proceeding_note_encrypted IS NOT NULL ORDER BY id FOR UPDATE")
            .select_as::<(i64, Encrypted<String>)>()
            .await?;
        let mut count = 0;
        for (firm_id, note) in rows {
            if note.uses_previous_key() {
                let encrypted = crypt::encrypt_string(note.as_str())?;
                tx.query("UPDATE firms SET finance_tax_proceeding_note_encrypted=$1 WHERE id=$2")
                    .bind(encrypted)
                    .bind(firm_id)
                    .update()
                    .await?;
                count += 1;
            }
        }
        Ok(count + client_documents)
    })
    .await
}

pub fn retention_until(issued_on: Date) -> laravel::Result<Date> {
    let year = issued_on.year().checked_add(5).ok_or_else(|| laravel::abort(422))?;
    Date::from_str(&format!("{year:04}-12-31")).map_err(|_| laravel::abort(422))
}

pub fn csv_text(value: &str) -> String {
    let safe = if matches!(value.chars().next(), Some('=' | '+' | '-' | '@' | '\t' | '\r')) {
        format!("'{value}")
    } else {
        value.to_owned()
    };
    format!("\"{}\"", safe.replace('"', "\"\""))
}

async fn lock_firm(tx: &mut AnyTransaction<'_>, firm_id: i64) -> laravel::Result<()> {
    tx.query("SELECT id FROM firms WHERE id=$1 FOR UPDATE")
        .bind(firm_id)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    Ok(())
}

async fn audit_tx(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    user_id: i64,
    action: &str,
    subject_type: &str,
    subject_id: i64,
    metadata: serde_json::Value,
) -> laravel::Result<()> {
    tx.query(
        "INSERT INTO activity_log(firm_id,user_id,action,subject_type,subject_id,metadata,created_at)
        VALUES($1,$2,$3,$4,$5,$6,now())",
    )
    .bind(firm_id)
    .bind(user_id)
    .bind(action)
    .bind(subject_type)
    .bind(subject_id)
    .bind(metadata)
    .insert()
    .await?;
    Ok(())
}
