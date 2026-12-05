//! Budgeting, legal books, accountant exports and tax-document retention (#50).
use laravel::crypt::Encrypted;
use laravel::db::{self, AnyTransaction, FromRow};
use laravel::time::civil::Date;
use serde::Serialize;
use serde_json::json;
use std::str::FromStr;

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
    pub invoice_number: String,
    pub irrf_cents: String,
    pub csrf_cents: String,
    pub iss_cents: String,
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
}

#[derive(FromRow)]
struct ExportLedgerRow {
    id: i64,
    occurred_on: String,
    competence_month: String,
    direction: String,
    amount_cents: i64,
    category: String,
    case_reference: Option<String>,
    sealed: bool,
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
    pub autonomo: Vec<AutonomoRow>,
    pub autonomo_year_summary: Vec<AutonomoRow>,
    pub personal_expenses_cents: String,
    pub third_party_subledger_note: &'static str,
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
                   COALESCE(sum(CASE WHEN e.direction='entrada' THEN e.amount_cents ELSE -e.amount_cents END),0)::bigint AS actual
            FROM finance_entries e JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id
            JOIN firms f ON f.id=e.firm_id
            WHERE e.firm_id={firm_id}
              AND (CASE WHEN f.revenue_recognition='caixa' THEN e.occurred_on ELSE e.competence_month END) >= make_date({year}::int,1,1)
              AND (CASE WHEN f.revenue_recognition='caixa' THEN e.occurred_on ELSE e.competence_month END) < make_date({year}::int+1,1,1)
              AND c.nature NOT IN ('transferencia','passivo_terceiros','despesa_pessoal')
            GROUP BY c.id, EXTRACT(MONTH FROM CASE WHEN f.revenue_recognition='caixa' THEN e.occurred_on ELSE e.competence_month END)
         )
         SELECT l.id,l.category_id,c.name AS category_name,l.month,l.planned_cents::text AS planned_cents,
            COALESCE(a.actual,0)::text AS actual_cents,
            (COALESCE(a.actual,0)-l.planned_cents)::text AS variance_cents,
            CASE WHEN l.planned_cents=0 THEN NULL ELSE (((COALESCE(a.actual,0)-l.planned_cents)::numeric * 10000 /
              l.planned_cents)::bigint)::text END AS variance_bps
         FROM finance_budget_lines l JOIN budget b ON b.id=l.budget_id
         JOIN finance_categories c ON c.firm_id=l.firm_id AND c.id=l.category_id
         LEFT JOIN actuals a ON a.category_id=l.category_id AND a.month=l.month
         WHERE l.firm_id={firm_id} ORDER BY l.month,c.name,c.id"
    )
    .select_as::<BudgetLine>()
    .await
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
        let budget_id = tx
            .query(
                "INSERT INTO finance_budgets (firm_id,year,created_by) VALUES ($1,$2,$3)
            ON CONFLICT (firm_id,year) DO UPDATE SET updated_at=now() RETURNING id",
            )
            .bind(firm_id)
            .bind(year)
            .bind(created_by)
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(500))?;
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
    if from_year == to_year || !(1900..=2200).contains(&to_year) || !(-10_000..=100_000).contains(&adjustment_bps) {
        return Err(laravel::abort(422));
    }
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        let source = tx.query("SELECT id FROM finance_budgets WHERE firm_id=$1 AND year=$2 FOR SHARE")
            .bind(firm_id).bind(from_year).scalar::<i64>().await?.ok_or_else(|| laravel::abort(404))?;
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

pub async fn books_report(firm_id: i64, from: &str, until: &str) -> laravel::Result<BooksReport> {
    let fiscal = db::query!("SELECT legal_form,revenue_recognition FROM firms WHERE id={firm_id}")
        .select_one_as::<(String, String)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let cash_book = crate::services::finance::book(firm_id, from, until).await?;
    let cash_basis = basis_rows(firm_id, from, until, "cash").await?;
    let accrual_basis = basis_rows(firm_id, from, until, "accrual").await?;
    let withholding = db::query!(
        "SELECT to_char(i.competence_month,'YYYY-MM') AS month,c.name AS payer,COALESCE(i.invoice_number,'') AS invoice_number,
         i.irrf_cents::text AS irrf_cents,i.csrf_cents::text AS csrf_cents,i.iss_cents::text AS iss_cents,
         (i.irrf_cents+i.csrf_cents+i.iss_cents)::text AS total_cents
         FROM invoices i JOIN contacts c ON c.firm_id=i.firm_id AND c.id=i.client_contact_id
         WHERE i.firm_id={firm_id} AND i.status='emitida' AND i.competence_month >= ({from}||'-01')::date
          AND i.competence_month < (({until}||'-01')::date + interval '1 month')
          AND (i.irrf_cents+i.csrf_cents+i.iss_cents)>0 ORDER BY i.competence_month,c.name,i.invoice_number"
    ).select_as::<WithholdingRow>().await?;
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
        "SELECT COALESCE(sum(e.amount_cents),0)::text FROM finance_entries e JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id
        WHERE e.firm_id={firm_id} AND c.nature='despesa_pessoal' AND e.occurred_on >= ({from}||'-01')::date
          AND e.occurred_on < (({until}||'-01')::date + interval '1 month')"
    ).scalar::<String>().await?.unwrap_or_else(|| "0".to_owned());
    Ok(BooksReport {
        legal_form: fiscal.0,
        recognition: fiscal.1,
        cash_book,
        cash_basis,
        accrual_basis,
        withholding,
        autonomo,
        autonomo_year_summary,
        personal_expenses_cents,
        third_party_subledger_note: "TODO(#134): subledger de valores de terceiros será alimentado por client_fund_balances.",
    })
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
            "SELECT to_char(e.competence_month,'YYYY-MM') AS month,e.direction,sum(e.amount_cents)::text AS total_cents
             FROM finance_entries e JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id
             WHERE e.firm_id={firm_id} AND e.competence_month >= ({from}||'-01')::date AND e.competence_month < (({until}||'-01')::date + interval '1 month')
              AND c.nature NOT IN ('transferencia','passivo_terceiros','despesa_pessoal') GROUP BY 1,2 ORDER BY 1,2"
        ).select_as::<BasisRow>().await
    }
}

async fn autonomo_rows(firm_id: i64, from: &str, until: &str) -> laravel::Result<Vec<AutonomoRow>> {
    db::query!(
        "SELECT to_char(e.occurred_on,'YYYY-MM') AS month,
          CASE WHEN e.direction='entrada' THEN CASE WHEN COALESCE(c.is_company,false) THEN 'PJ' ELSE 'PF' END ELSE '—' END AS payer_type,
          e.direction,sum(e.amount_cents)::text AS total_cents
         FROM finance_entries e JOIN finance_categories fc ON fc.firm_id=e.firm_id AND fc.id=e.category_id
         LEFT JOIN finance_entry_links l ON l.firm_id=e.firm_id AND l.entry_id=e.id
         LEFT JOIN contacts c ON c.firm_id=l.firm_id AND c.id=l.contact_id
         WHERE e.firm_id={firm_id} AND e.occurred_on >= ({from}||'-01')::date AND e.occurred_on < (({until}||'-01')::date + interval '1 month')
           AND fc.nature NOT IN ('transferencia','passivo_terceiros','despesa_pessoal')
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
    db::query!(
        "WITH activity AS (
            SELECT i.client_contact_id AS contact_id, max(i.issued_on) AS last_on FROM invoices i
            WHERE i.firm_id={firm_id} AND i.status IN ('emitida','cancelada') GROUP BY i.client_contact_id
            UNION ALL
            SELECT l.contact_id,max(s.paid_on) FROM finance_title_settlements s
            JOIN finance_title_links l ON l.firm_id=s.firm_id AND l.title_id=s.title_id
            WHERE s.firm_id={firm_id} AND l.contact_id IS NOT NULL GROUP BY l.contact_id
         ), last_activity AS (
            SELECT contact_id,max(last_on) AS last_on FROM activity GROUP BY contact_id
         )
         SELECT c.id AS contact_id,c.name AS client_name,la.last_on::text AS last_billing_or_payment_on,
           c.contract_mandate_ended_on::text AS contract_mandate_ended_on,
           GREATEST(CASE WHEN la.last_on IS NULL THEN NULL ELSE (make_date(extract(year from la.last_on)::int+6,1,1)-1)::date END,
                    CASE WHEN c.contract_mandate_ended_on IS NULL THEN NULL ELSE (c.contract_mandate_ended_on+interval '5 years')::date END)::text AS retention_ends_on
         FROM contacts c LEFT JOIN last_activity la ON la.contact_id=c.id
         WHERE c.firm_id={firm_id} AND c.contact_type='client' ORDER BY c.name,c.id"
    ).select_as::<RetentionClientRow>().await
}

pub async fn accountant_csv(firm_id: i64, kind: &str, from: &str, until: &str) -> laravel::Result<String> {
    let mut csv = String::new();
    match kind {
        "ledger" => {
            csv.push_str("id,data_movimento,competencia,direcao,valor_centavos,categoria,processo,descricao\r\n");
            let rows = db::query!(
                "SELECT e.id,e.occurred_on::text AS occurred_on,e.competence_month::text AS competence_month,e.direction,e.amount_cents,
                  c.name AS category,COALESCE(CASE WHEN lc.is_sealed THEN 'Processo restrito' ELSE COALESCE(lc.case_number,lc.title) END,'') AS case_reference,
                  COALESCE(lc.is_sealed,false) AS sealed,e.description
                 FROM finance_entries e JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id
                 LEFT JOIN finance_entry_links l ON l.firm_id=e.firm_id AND l.entry_id=e.id
                 LEFT JOIN legal_cases lc ON lc.firm_id=l.firm_id AND lc.id=l.legal_case_id
                 WHERE e.firm_id={firm_id} AND e.occurred_on >= ({from}||'-01')::date
                   AND e.occurred_on < (({until}||'-01')::date+interval '1 month') ORDER BY e.occurred_on,e.id"
            ).select_as::<ExportLedgerRow>().await?;
            for row in rows {
                let description = if row.sealed { "Processo restrito" } else { row.description.as_str() };
                csv.push_str(&format!("{},{},{},{},{},{},{},{}\r\n", row.id, row.occurred_on, row.competence_month,
                    csv_text(&row.direction), row.amount_cents, csv_text(&row.category), csv_text(&row.case_reference.unwrap_or_default()), csv_text(description)));
            }
        }
        "accounts" => {
            csv.push_str("id,tipo,nome,ativa\r\n");
            let rows = db::query!("SELECT id,kind,name,active FROM finance_accounts WHERE firm_id={firm_id} ORDER BY id")
                .select_as::<(i64,String,String,bool)>().await?;
            for (id,kind,name,active) in rows { csv.push_str(&format!("{},{},{},{}\r\n",id,csv_text(&kind),csv_text(&name),active)); }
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
                 t.status,COALESCE(lc.is_sealed,false) AS sealed,t.description
                 FROM finance_titles t JOIN finance_categories c ON c.firm_id=t.firm_id AND c.id=t.category_id
                 LEFT JOIN finance_title_links l ON l.firm_id=t.firm_id AND l.title_id=t.id
                 LEFT JOIN legal_cases lc ON lc.firm_id=l.firm_id AND lc.id=l.legal_case_id
                 WHERE t.firm_id={firm_id} AND t.issued_on >= ({from}||'-01')::date AND t.issued_on < (({until}||'-01')::date+interval '1 month')
                 ORDER BY t.issued_on,t.id"
            ).select_as::<ExportTitleRow>().await?;
            for row in rows {
                let description = if row.sealed { "Processo restrito" } else { row.description.as_str() };
                csv.push_str(&format!("{},{},{},{},{},{},{},{},{},{},{}\r\n",row.id,csv_text(&row.kind),csv_text(&row.category),
                    csv_text(row.document_number.as_deref().unwrap_or("")),row.issued_on,row.due_on,row.competence_month,row.amount_cents,row.paid_cents,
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
            let rows = db::query!(
                "SELECT i.id,COALESCE(i.invoice_number,''),i.status,c.name,i.issued_on::text AS issued_on,i.competence_month::text AS competence,
                 i.gross_cents,i.irrf_cents,i.csrf_cents,i.iss_cents,i.net_cents FROM invoices i
                 JOIN contacts c ON c.firm_id=i.firm_id AND c.id=i.client_contact_id
                 WHERE i.firm_id={firm_id} AND i.status='emitida' AND i.issued_on >= ({from}||'-01')::date
                  AND i.issued_on < (({until}||'-01')::date+interval '1 month') ORDER BY i.issued_on,i.id"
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
            csv.push_str("ano,categoria,mes,planejado_centavos,realizado_centavos,variacao_centavos,variacao_bps\r\n");
            let year = from.get(..4).and_then(|y| y.parse::<i16>().ok()).ok_or_else(|| laravel::abort(422))?;
            for row in budget_lines(firm_id,year).await? {
                if row.month.to_string().parse::<u8>().is_ok_and(|month| {
                    let m=format!("{year:04}-{month:02}"); m.as_str()>=from && m.as_str()<=until
                }) {
                    csv.push_str(&format!("{year},{},{},{},{},{},{}\r\n",csv_text(&row.category_name),row.month,
                        row.planned_cents,row.actual_cents,row.variance_cents,row.variance_bps.unwrap_or_default()));
                }
            }
        }
        "third_party_subledger" => csv.push_str("conta,observacao\r\n,TODO(#134): seção pendente de client_fund_balances\r\n"),
        "readme" => return Ok("Exportação contábil ActaZ\r\n\r\nTodos os valores monetários são inteiros em centavos de BRL. Datas usam ISO 8601 (AAAA-MM-DD) e competências usam AAAA-MM. Campos textuais são escapados para CSV e protegidos contra fórmulas de planilhas.\r\nArquivos: ledger, accounts, categories, titles, settlements, invoices, expenses, budget_actual e third_party_subledger.\r\nDescrições vinculadas a processos sigilosos são substituídas por Processo restrito. Arquivos de comprovantes não são incluídos; somente a referência e a contagem são exportadas.\r\n".to_owned()),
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
    db::query!("SELECT finance_tax_proceeding_open,finance_tax_proceeding_note FROM firms WHERE id={firm_id}")
        .select_one_as::<(bool, Option<String>)>()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

pub async fn set_tax_proceeding(firm_id: i64, open: bool, note: Option<&str>, user_id: i64) -> laravel::Result<()> {
    if open && note.is_none_or(|value| value.trim().is_empty() || value.chars().count() > 240) {
        return Err(laravel::abort(422));
    }
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        tx.query(
            "UPDATE firms SET finance_tax_proceeding_open=$1,finance_tax_proceeding_note=$2,
          finance_tax_proceeding_updated_by=$3,updated_at=now() WHERE id=$4",
        )
        .bind(open)
        .bind(if open { note.map(str::trim) } else { None })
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
            json!({"kind":"tax_proceeding","open":open}),
        )
        .await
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
