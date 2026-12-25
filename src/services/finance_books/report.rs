use laravel::db::{self, FromRow};
use serde::{Deserialize, Serialize};

use crate::models::{LegalCase, SealedCaseView};
use crate::services::client_documents;
use crate::services::client_funds::ClientFundSubledgerBalance;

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
    /// `None` when a typed amount replaces it.
    pub irrf_cents: Option<String>,
    /// `None` when it was not calculated.
    pub csll_cents: Option<String>,
    /// PIS, COFINS and CSLL together, only on invoices from before the new rules.
    pub csrf_cents: String,
    pub iss_cents: String,
    /// Federal taxes withheld by the client, typed by a person; never a calculated tax.
    pub typed_withheld_cents: Option<String>,
    pub total_cents: String,
}

#[derive(Debug, Serialize, FromRow)]
pub struct WithholdingTotalRow {
    pub month: String,
    pub payer: String,
    pub payer_id: i64,
    pub payer_document_masked: String,
    pub total_cents: String,
    /// Invoices whose withheld PIS, COFINS and CSLL were neither calculated nor typed.
    pub not_calculated: i64,
    /// Invoices whose federal withholding was typed by a person. The total includes it.
    pub typed: i64,
}

#[derive(Clone, Debug, Deserialize, Serialize, FromRow)]
pub struct AutonomoRow {
    pub month: String,
    pub payer_type: String,
    pub direction: String,
    pub total_cents: String,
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
    let (withholding, withholding_totals) = withholding_sections(firm_id, from, until).await?;
    let (autonomo, autonomo_year_summary) = autonomo_sections(&fiscal.0, firm_id, from, until).await?;
    let personal_expenses_cents = personal_expenses_total(firm_id, from, until).await?;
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

/// Income and expense recognised in one month, as the books page shows them.
#[derive(Debug, Serialize)]
pub struct MonthResult {
    pub month: String,
    /// The firm's revenue recognition: `caixa` or `competencia`.
    pub recognition: String,
    pub income_cents: String,
    pub expense_cents: String,
    pub result_cents: String,
}

/// The month's result on the firm's basis; an autônomo's books are always on the cash basis.
pub async fn month_result(firm_id: i64, month: &str) -> laravel::Result<MonthResult> {
    let fiscal = db::query!("SELECT legal_form,revenue_recognition FROM firms WHERE id={firm_id}")
        .select_one_as::<(String, String)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let autonomo = fiscal.0 == "autonomo_pf";
    let recognition = if autonomo { "caixa".to_owned() } else { fiscal.1 };
    let (income, expense) = if autonomo {
        autonomo_totals(&autonomo_rows(firm_id, month, month).await?)?
    } else {
        let basis = if recognition == "caixa" { "cash" } else { "accrual" };
        basis_totals(&basis_rows(firm_id, month, month, basis).await?)?
    };
    Ok(MonthResult {
        month: month.to_owned(),
        recognition,
        income_cents: income.to_string(),
        expense_cents: expense.to_string(),
        result_cents: (income - expense).to_string(),
    })
}

/// Who paid an autônomo in the month, and what was spent; `None` for every other legal form. The closing stores it,
/// because the type of a payer follows the document of the contact, which may change later.
pub(crate) async fn payer_split(firm_id: i64, month: &str) -> laravel::Result<Option<Vec<AutonomoRow>>> {
    let autonomo = db::query!("SELECT legal_form='autonomo_pf' FROM firms WHERE id={firm_id}")
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    if !autonomo {
        return Ok(None);
    }
    Ok(Some(autonomo_rows(firm_id, month, month).await?))
}

fn basis_totals(rows: &[BasisRow]) -> laravel::Result<(i128, i128)> {
    let mut totals = (0, 0);
    for row in rows {
        let amount = cents(&row.total_cents)?;
        if row.direction == "entrada" {
            totals.0 += amount;
        } else {
            totals.1 += amount;
        }
    }
    Ok(totals)
}

/// Autônomo rows are signed: those without a payer type are deductible expenses, the others receipts.
fn autonomo_totals(rows: &[AutonomoRow]) -> laravel::Result<(i128, i128)> {
    let mut totals = (0, 0);
    for row in rows {
        let amount = cents(&row.total_cents)?;
        if row.payer_type == "—" {
            totals.1 += amount;
        } else {
            totals.0 += amount;
        }
    }
    Ok(totals)
}

fn cents(value: &str) -> laravel::Result<i128> {
    value.parse().map_err(|_| laravel::abort(500))
}

/// Withheld taxes per invoice, and their totals per payer and month.
async fn withholding_sections(
    firm_id: i64,
    from: &str,
    until: &str,
) -> laravel::Result<(Vec<WithholdingRow>, Vec<WithholdingTotalRow>)> {
    let mut withholding = db::query!(
        "SELECT to_char(i.issued_on,'YYYY-MM') AS month,c.name AS payer,c.id AS payer_id,
         COALESCE((SELECT '••••' || right(d.cnpj,4) FROM domicilio_clients d WHERE d.firm_id=c.firm_id AND d.contact_id=c.id LIMIT 1),'não informado') AS payer_document_masked,
         COALESCE(i.invoice_number,'') AS invoice_number,
         CASE WHEN i.irrf_calculated THEN i.irrf_cents::text END AS irrf_cents,
         CASE WHEN i.contributions_calculated THEN i.csll_cents::text END AS csll_cents,
         i.csrf_cents::text AS csrf_cents,i.iss_cents::text AS iss_cents,
         i.typed_withheld_cents::text AS typed_withheld_cents,
         (i.irrf_cents+i.csll_cents+i.csrf_cents+i.iss_cents+COALESCE(i.typed_withheld_cents,0))::text AS total_cents
         FROM invoices i JOIN contacts c ON c.firm_id=i.firm_id AND c.id=i.client_contact_id
         WHERE i.firm_id={firm_id} AND i.status='emitida' AND i.issued_on >= ({from}||'-01')::date
          AND i.issued_on < (({until}||'-01')::date + interval '1 month')
          AND (i.irrf_cents+i.csll_cents+i.csrf_cents+i.iss_cents>0 OR NOT i.contributions_calculated) ORDER BY i.issued_on,c.id,i.invoice_number"
    ).select_as::<WithholdingRow>().await?;
    let mut withholding_totals = db::query!(
        "SELECT to_char(i.issued_on,'YYYY-MM') AS month,c.name AS payer,c.id AS payer_id,
         COALESCE((SELECT '••••' || right(d.cnpj,4) FROM domicilio_clients d WHERE d.firm_id=c.firm_id AND d.contact_id=c.id LIMIT 1),'não informado') AS payer_document_masked,
         sum(i.irrf_cents+i.csll_cents+i.csrf_cents+i.iss_cents+COALESCE(i.typed_withheld_cents,0))::text AS total_cents,
         count(*) FILTER (WHERE NOT i.contributions_calculated AND i.typed_withheld_cents IS NULL) AS not_calculated,
         count(i.typed_withheld_cents) AS typed
         FROM invoices i JOIN contacts c ON c.firm_id=i.firm_id AND c.id=i.client_contact_id
         WHERE i.firm_id={firm_id} AND i.status='emitida' AND i.issued_on >= ({from}||'-01')::date
          AND i.issued_on < (({until}||'-01')::date + interval '1 month')
          AND (i.irrf_cents+i.csll_cents+i.csrf_cents+i.iss_cents>0 OR NOT i.contributions_calculated) GROUP BY 1,c.id,c.name,c.firm_id ORDER BY 1,c.id"
    ).select_as::<WithholdingTotalRow>().await?;
    show_client_documents(firm_id, &mut withholding, &mut withholding_totals).await?;
    Ok((withholding, withholding_totals))
}

/// The document of the client counts; the monitored CNPJ of the Domicílio only fills in for a client without one.
async fn show_client_documents(
    firm_id: i64,
    rows: &mut [WithholdingRow],
    totals: &mut [WithholdingTotalRow],
) -> laravel::Result<()> {
    let documents = client_documents::masked_by_contact(firm_id).await?;
    let shown = rows
        .iter_mut()
        .map(|row| (row.payer_id, &mut row.payer_document_masked));
    let shown = shown.chain(
        totals
            .iter_mut()
            .map(|row| (row.payer_id, &mut row.payer_document_masked)),
    );
    for (payer_id, masked) in shown {
        if let Some(document) = documents.get(&payer_id) {
            masked.clone_from(document);
        }
    }
    Ok(())
}

/// Autónomo rows and their yearly summary; both empty unless the firm is an autônomo (PF).
async fn autonomo_sections(
    legal_form: &str,
    firm_id: i64,
    from: &str,
    until: &str,
) -> laravel::Result<(Vec<AutonomoRow>, Vec<AutonomoRow>)> {
    if legal_form != "autonomo_pf" {
        return Ok((Vec::new(), Vec::new()));
    }
    let live = autonomo_rows(firm_id, from, until).await?;
    let autonomo = with_closed_splits(live, closed_splits(firm_id, from, until).await?);
    let summary = autonomo_summary(&autonomo);
    Ok((autonomo, summary))
}

/// The splits that were stored when months of the period were closed.
async fn closed_splits(firm_id: i64, from: &str, until: &str) -> laravel::Result<Vec<(String, Vec<AutonomoRow>)>> {
    let rows = db::query!(
        "SELECT to_char(month,'YYYY-MM'),payer_split::text FROM finance_month_closures
         WHERE firm_id={firm_id} AND reopened_at IS NULL AND payer_split IS NOT NULL
           AND month >= ({from}||'-01')::date AND month <= ({until}||'-01')::date"
    )
    .select_as::<(String, String)>()
    .await?;
    rows.into_iter()
        .map(|(month, split)| Ok((month, serde_json::from_str(&split).map_err(|_| laravel::abort(500))?)))
        .collect()
}

/// A closed month keeps the split of its closing.
fn with_closed_splits(live: Vec<AutonomoRow>, closed: Vec<(String, Vec<AutonomoRow>)>) -> Vec<AutonomoRow> {
    let open = live
        .into_iter()
        .filter(|row| !closed.iter().any(|(month, _)| *month == row.month));
    let mut rows: Vec<AutonomoRow> = open.collect();
    rows.extend(closed.into_iter().flat_map(|(_, split)| split));
    // Stable: the rows of a month keep the order of the query.
    rows.sort_by(|a, b| a.month.cmp(&b.month));
    rows
}

async fn personal_expenses_total(firm_id: i64, from: &str, until: &str) -> laravel::Result<String> {
    let today = crate::services::finance::today()?;
    db::query!(
        "SELECT COALESCE(sum(CASE WHEN e.direction='saida' THEN e.amount_cents ELSE -e.amount_cents END),0)::text FROM finance_entries e JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id
        WHERE e.firm_id={firm_id} AND c.nature='despesa_pessoal' AND e.occurred_on >= ({from}||'-01')::date
          AND e.occurred_on < (({until}||'-01')::date + interval '1 month') AND e.occurred_on<={today}::date"
    ).scalar::<String>().await.map(|value| value.unwrap_or_else(|| "0".to_owned()))
}

/// Keep the liability subledger case-aware for the books page and accountant export.
/// Inaccessible case balances are combined so their clients, case count and individual amounts stay hidden.
pub(super) async fn visible_client_fund_subledger(
    firm_id: i64,
    user_id: i64,
) -> laravel::Result<Vec<ClientFundSubledgerBalance>> {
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
        let today = crate::services::finance::today()?;
        db::query!(
            "SELECT to_char(e.occurred_on,'YYYY-MM') AS month,e.direction,sum(e.amount_cents)::text AS total_cents
             FROM finance_entries e JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id
             WHERE e.firm_id={firm_id} AND e.occurred_on >= ({from}||'-01')::date AND e.occurred_on < (({until}||'-01')::date + interval '1 month') AND e.occurred_on<={today}::date
              AND c.nature NOT IN ('transferencia','passivo_terceiros','despesa_pessoal') GROUP BY 1,2 ORDER BY 1,2"
        ).select_as::<BasisRow>().await
    } else {
        db::query!(
            "SELECT to_char(m.month,'YYYY-MM') AS month,m.direction,sum(m.amount_cents)::text AS total_cents
             FROM finance_accrual_movements m
             WHERE m.firm_id={firm_id} AND m.month >= ({from}||'-01')::date AND m.month < (({until}||'-01')::date + interval '1 month')
              AND m.nature NOT IN ('transferencia','passivo_terceiros','despesa_pessoal') GROUP BY 1,2 ORDER BY 1,2"
        ).select_as::<BasisRow>().await
    }
}

/// The document says whether the payer is a company. While an old number waits for a person (ADR 0096), the contact does.
async fn autonomo_rows(firm_id: i64, from: &str, until: &str) -> laravel::Result<Vec<AutonomoRow>> {
    let today = crate::services::finance::today()?;
    db::query!(
        "SELECT to_char(e.occurred_on,'YYYY-MM') AS month,
          CASE WHEN fc.nature='receita' THEN CASE WHEN d.document_kind='cnpj' THEN 'PJ' WHEN d.document_kind='cpf' THEN 'PF'
             WHEN c.tax_document_encrypted IS NULL THEN 'Não classificado' WHEN c.is_company THEN 'PJ' ELSE 'PF' END ELSE '—' END AS payer_type,
          CASE WHEN fc.nature='receita' THEN CASE WHEN e.direction='entrada' THEN 'entrada' ELSE 'saida' END
               ELSE CASE WHEN e.direction='saida' THEN 'saida' ELSE 'entrada' END END AS direction,
          sum(CASE
            WHEN (fc.nature='receita' AND e.direction='entrada') OR (fc.nature='despesa' AND e.direction='saida') THEN e.amount_cents
            ELSE -e.amount_cents END)::text AS total_cents
         FROM finance_entries e JOIN finance_categories fc ON fc.firm_id=e.firm_id AND fc.id=e.category_id
         LEFT JOIN finance_entry_links l ON l.firm_id=e.firm_id AND l.entry_id=COALESCE(e.reverses_entry_id,e.id)
         LEFT JOIN finance_contact_documents d ON d.firm_id=l.firm_id AND d.contact_id=l.contact_id
         LEFT JOIN contacts c ON c.firm_id=l.firm_id AND c.id=l.contact_id
         WHERE e.firm_id={firm_id} AND e.occurred_on >= ({from}||'-01')::date AND e.occurred_on < (({until}||'-01')::date + interval '1 month') AND e.occurred_on<={today}::date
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
