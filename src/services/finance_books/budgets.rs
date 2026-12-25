use laravel::db::{self, FromRow};
use serde::Serialize;
use serde_json::json;

use super::*;
use crate::models::deadline_workflow::invalid;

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

pub async fn budgets(firm_id: i64) -> laravel::Result<Vec<BudgetSummary>> {
    db::query!("SELECT id, year FROM finance_budgets WHERE firm_id={firm_id} ORDER BY year DESC")
        .select_as::<BudgetSummary>()
        .await
}

async fn uses_cash_basis(firm_id: i64) -> laravel::Result<bool> {
    db::query!("SELECT revenue_recognition='caixa' FROM firms WHERE id={firm_id}")
        .scalar::<bool>()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

/// Planned and actual amounts of a year. The actual ones follow the basis of the books: the money of each day by cash,
/// up to today, and by accrual the same movements as the books, unpaid bills and invoices included.
pub async fn budget_lines(firm_id: i64, year: i16) -> laravel::Result<Vec<BudgetLine>> {
    let cash_basis = uses_cash_basis(firm_id).await?;
    let today = crate::services::finance::today()?;
    db::query!(
        "WITH budget AS (
            SELECT id FROM finance_budgets WHERE firm_id={firm_id} AND year={year}
         ), actuals AS (
            SELECT m.category_id, EXTRACT(MONTH FROM m.recognized_on)::smallint AS month,
                   sum(CASE WHEN (m.direction='saida') = (m.nature IN ('despesa','retirada_socio'))
                       THEN m.amount_cents ELSE -m.amount_cents END)::bigint AS actual
            FROM (
                SELECT e.category_id,e.occurred_on AS recognized_on,c.nature,e.direction,e.amount_cents
                FROM finance_entries e JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id
                WHERE {cash_basis} AND e.firm_id={firm_id} AND e.occurred_on<={today}::date
                UNION ALL
                SELECT a.category_id,a.month,a.nature,a.direction,a.amount_cents
                FROM finance_accrual_movements a WHERE NOT {cash_basis} AND a.firm_id={firm_id}
            ) m
            WHERE m.recognized_on >= make_date({year}::int,1,1) AND m.recognized_on < make_date({year}::int+1,1,1)
              AND m.nature NOT IN ('transferencia','passivo_terceiros','despesa_pessoal')
            GROUP BY 1,2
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
    let today = crate::services::finance::today()?;
    db::query!(
        "SELECT COALESCE(sum(CASE WHEN e.direction='saida' THEN e.amount_cents ELSE -e.amount_cents END),0)::text FROM finance_entries e
         JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id
         JOIN firms f ON f.id=e.firm_id
         WHERE e.firm_id={firm_id} AND c.nature='despesa_pessoal'
          AND (f.revenue_recognition<>'caixa' OR e.occurred_on<={today}::date)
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
        let budget_id = find_or_create_budget(tx, firm_id, year, created_by).await?;
        tx.query("UPDATE finance_budgets SET updated_at=now() WHERE firm_id=$1 AND id=$2")
            .bind(firm_id)
            .bind(budget_id)
            .update()
            .await?;
        insert_budget_lines(tx, firm_id, budget_id, lines).await?;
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

/// Returns the budget id for the year, locking the existing row or creating it.
async fn find_or_create_budget(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    year: i16,
    created_by: i64,
) -> laravel::Result<i64> {
    if let Some(id) = tx
        .query("SELECT id FROM finance_budgets WHERE firm_id=$1 AND year=$2 FOR UPDATE")
        .bind(firm_id)
        .bind(year)
        .scalar::<i64>()
        .await?
    {
        return Ok(id);
    }
    tx.query("INSERT INTO finance_budgets (firm_id,year,created_by) VALUES ($1,$2,$3) RETURNING id")
        .bind(firm_id)
        .bind(year)
        .bind(created_by)
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(500))
}

/// Upserts each planned amount after checking that the category accepts a budget.
async fn insert_budget_lines(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    budget_id: i64,
    lines: &[(i64, i16, i64)],
) -> laravel::Result<()> {
    for (index, (category_id, month, cents)) in lines.iter().enumerate() {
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
            let field = format!("lines.{index}.planned_cents");
            return Err(invalid(&field, "Esta categoria não aceita orçamento."));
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
    Ok(())
}

/// Refuses a copy before anything is read, each problem under the field the person filled in.
fn check_copy_request(from_year: i16, to_year: i16, adjustment_bps: i32) -> laravel::Result<()> {
    if !(1900..=2200).contains(&from_year) {
        return Err(invalid("from_year", "Escolha um ano com orçamento salvo."));
    }
    if !(1900..=2200).contains(&to_year) {
        return Err(invalid("to_year", "Informe um ano entre 1900 e 2200."));
    }
    if from_year == to_year {
        return Err(invalid("to_year", "Escolha um ano diferente do ano copiado."));
    }
    if !(-10_000..=100_000).contains(&adjustment_bps) {
        return Err(invalid("adjustment_bps", "Informe um ajuste entre -100% e 1.000%."));
    }
    Ok(())
}

pub async fn copy_budget(
    firm_id: i64,
    from_year: i16,
    to_year: i16,
    adjustment_bps: i32,
    created_by: i64,
    audit_user_id: i64,
) -> laravel::Result<i64> {
    check_copy_request(from_year, to_year, adjustment_bps)?;
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        let source = tx.query("SELECT id FROM finance_budgets WHERE firm_id=$1 AND year=$2 FOR SHARE")
            .bind(firm_id).bind(from_year).scalar::<i64>().await?
            .ok_or_else(|| invalid("from_year", "Não há orçamento salvo nesse ano."))?;
        if tx.query("SELECT EXISTS(SELECT 1 FROM finance_budgets WHERE firm_id=$1 AND year=$2)")
            .bind(firm_id).bind(to_year).scalar::<bool>().await?.unwrap_or(false) {
            return Err(invalid("to_year", "Esse ano já tem um orçamento. Escolha outro ano."));
        }
        let target = tx.query("INSERT INTO finance_budgets (firm_id,year,created_by) VALUES ($1,$2,$3) RETURNING id")
            .bind(firm_id).bind(to_year).bind(created_by).scalar::<i64>().await?;
        let target = target.ok_or_else(|| laravel::abort(500))?;
        let lines = tx.query("SELECT category_id,month,planned_cents FROM finance_budget_lines WHERE firm_id=$1 AND budget_id=$2 ORDER BY category_id,month")
            .bind(firm_id).bind(source).select_as::<(i64,i16,i64)>().await?;
        for (category_id, month, planned) in lines {
            let numerator = i128::from(planned) * (10_000 + i128::from(adjustment_bps));
            let adjusted = (numerator + 5_000) / 10_000;
            let adjusted = i64::try_from(adjusted)
                .map_err(|_| invalid("adjustment_bps", "Com esse ajuste, um valor fica alto demais."))?;
            tx.query("INSERT INTO finance_budget_lines (firm_id,budget_id,category_id,month,planned_cents) VALUES ($1,$2,$3,$4,$5)")
                .bind(firm_id).bind(target).bind(category_id).bind(month).bind(adjusted).insert().await?;
        }
        audit_tx(tx, firm_id, audit_user_id, "finance.budget.copied", "FinanceBudget", target,
            json!({"kind":"budget_copy","from_year":from_year,"to_year":to_year})).await?;
        Ok(target)
    }).await
}
