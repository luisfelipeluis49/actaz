use laravel::db::{self, Transaction};
use laravel::time::civil::Date;
use serde_json::json;

use super::book::{FIXED, FeeBook, MONTHLY, Month, Terms};
use super::load::book_tx;
use crate::services::case_fees::lock_firm;
use crate::services::crm_funnel::field_error;
use crate::support::money::Money;

const MAX_PAUSES: usize = 24;
const MAX_INSTALMENTS: usize = 120;

pub struct Pause<'a> {
    pub from_month: &'a str,
    pub to_month: Option<&'a str>,
}

pub struct PlannedInstalment<'a> {
    pub due_on: &'a str,
    pub amount_cents: i64,
}

/// How a case bills its agreed fee, whole: what is not in it goes away. Months are `yyyy-mm`.
pub struct PlanInput<'a> {
    pub case_id: i64,
    /// `FeeBook::revision` as the page showed it.
    pub revision: i32,
    pub first_month: Option<&'a str>,
    pub last_month: Option<&'a str>,
    pub pauses: Vec<Pause<'a>>,
    /// Only the ones that are on no invoice. The others stay as they are.
    pub instalments: Vec<PlannedInstalment<'a>>,
    pub charged_before_cents: i64,
    pub membership_id: i64,
    pub actor_id: i64,
}

/// The plan after its texts were read.
struct Checked {
    first_month: Option<Month>,
    last_month: Option<Month>,
    pauses: Vec<(Month, Option<Month>)>,
    instalments: Vec<(Date, i64)>,
}

pub async fn save_plan(firm_id: i64, input: PlanInput<'_>) -> laravel::Result<()> {
    let plan = Checked {
        first_month: optional_month(input.first_month, "first_month")?,
        last_month: optional_month(input.last_month, "last_month")?,
        pauses: read_pauses(&input.pauses)?,
        instalments: read_instalments(&input.instalments)?,
    };
    if plan
        .last_month
        .is_some_and(|last| plan.first_month.is_none_or(|first| last < first))
    {
        return Err(field_error(
            "last_month",
            "O último mês não pode ser antes do primeiro.",
        ));
    }
    if input.charged_before_cents < 0 {
        return Err(field_error("charged_before_brl", "Informe um valor a partir de zero."));
    }
    db::transaction(async |tx| save_plan_tx(tx, firm_id, &input, &plan).await).await
}

fn optional_month(text: Option<&str>, field: &str) -> laravel::Result<Option<Month>> {
    text.map(|text| Month::parse(text).ok_or_else(|| field_error(field, "Informe um mês válido.")))
        .transpose()
}

fn read_pauses(pauses: &[Pause<'_>]) -> laravel::Result<Vec<(Month, Option<Month>)>> {
    let wrong = || {
        field_error(
            "pauses",
            "Informe o primeiro mês de cada pausa, e um último mês que não venha antes dele.",
        )
    };
    if pauses.len() > MAX_PAUSES {
        return Err(field_error("pauses", "Informe até 24 pausas."));
    }
    let read = |pause: &Pause<'_>| {
        let from = Month::parse(pause.from_month).ok_or_else(wrong)?;
        let to = pause
            .to_month
            .map(|text| Month::parse(text).ok_or_else(wrong))
            .transpose()?;
        if to.is_some_and(|to| to < from) {
            return Err(wrong());
        }
        Ok((from, to))
    };
    pauses.iter().map(read).collect()
}

fn read_instalments(parts: &[PlannedInstalment<'_>]) -> laravel::Result<Vec<(Date, i64)>> {
    let read = |part: &PlannedInstalment<'_>| {
        let due_on = part.due_on.parse::<Date>().ok();
        due_on
            .filter(|day| part.amount_cents > 0 && (2000..=2100).contains(&day.year()))
            .map(|day| (day, part.amount_cents))
    };
    let read: Option<Vec<_>> = parts.iter().map(read).collect();
    read.filter(|parts| parts.len() <= MAX_INSTALMENTS).ok_or_else(|| {
        field_error(
            "instalments",
            "Informe o vencimento e o valor de cada parcela, em até 120 parcelas.",
        )
    })
}

async fn save_plan_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: &PlanInput<'_>,
    plan: &Checked,
) -> laravel::Result<()> {
    lock_firm(tx, firm_id).await?;
    let book = book_tx(tx, firm_id, input.case_id).await?;
    if book.revision != input.revision {
        return Err(field_error(
            "revision",
            "Outra pessoa alterou esta cobrança. Atualize a página e confira antes de salvar.",
        ));
    }
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date();
    let terms = book.current(today).cloned().ok_or_else(|| laravel::abort(404))?;
    check_months(&book, &terms, plan)?;
    check_total(&book, &terms, input, plan)?;
    store_plan_tx(tx, firm_id, input, plan).await?;
    replace_pauses_tx(tx, firm_id, input, plan).await?;
    replace_instalments_tx(tx, firm_id, input, plan).await?;
    tx.query(
        "INSERT INTO activity_log(firm_id,user_id,action,subject_type,subject_id,metadata,created_at)
              VALUES($1,$2,'finance.case_fee_plan.saved','LegalCase',$3,$4,now())",
    )
    .bind(firm_id)
    .bind(input.actor_id)
    .bind(input.case_id)
    .bind(json!({"kind":terms.fee_kind,"revision":input.revision + 1}))
    .insert()
    .await?;
    Ok(())
}

/// A monthly fee needs its first month, which is not before the agreement.
fn check_months(book: &FeeBook, terms: &Terms, plan: &Checked) -> laravel::Result<()> {
    if terms.fee_kind == MONTHLY && plan.first_month.is_none() {
        return Err(field_error("first_month", "Informe o primeiro mês a cobrar."));
    }
    let agreed = book.terms.iter().map(|terms| Month::of(terms.effective_on)).min();
    if plan
        .first_month
        .zip(agreed)
        .is_some_and(|(first, agreed)| first < agreed)
    {
        return Err(field_error(
            "first_month",
            "O acordo de honorários ainda não valia nesse mês.",
        ));
    }
    Ok(())
}

/// The open instalments of a fixed fee are all that is left of it. When another fee has taken its place, they can only
/// become less.
fn check_total(book: &FeeBook, terms: &Terms, input: &PlanInput<'_>, plan: &Checked) -> laravel::Result<()> {
    let planned: i64 = plan.instalments.iter().map(|part| part.1).sum();
    if terms.fee_kind != FIXED {
        let more = planned > book.open_cents();
        return if more {
            Err(field_error("instalments", "O honorário em vigor não tem parcelas."))
        } else {
            Ok(())
        };
    }
    let with_input = FeeBook {
        charged_before_cents: input.charged_before_cents,
        terms: vec![terms.clone()],
        ..book.clone()
    };
    let left = with_input.left_to_plan(terms.effective_on);
    if planned == left {
        return Ok(());
    }
    let text = format!(
        "As parcelas somam {}, e falta cobrar {} do valor combinado.",
        Money::brl(planned).format_pt_br(),
        Money::brl(left).format_pt_br()
    );
    Err(field_error("instalments", &text))
}

async fn store_plan_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: &PlanInput<'_>,
    plan: &Checked,
) -> laravel::Result<()> {
    tx.query(
        "INSERT INTO case_fee_plans(firm_id,legal_case_id,first_month,last_month,charged_before_cents,updated_by)
         VALUES($1,$2,$3,$4,$5,$6)
         ON CONFLICT(firm_id,legal_case_id) DO UPDATE SET first_month=EXCLUDED.first_month,
           last_month=EXCLUDED.last_month,charged_before_cents=EXCLUDED.charged_before_cents,
           updated_by=EXCLUDED.updated_by,updated_at=now(),revision=case_fee_plans.revision+1",
    )
    .bind(firm_id)
    .bind(input.case_id)
    .bind(plan.first_month.map(Month::first_day))
    .bind(plan.last_month.map(Month::first_day))
    .bind(input.charged_before_cents)
    .bind(input.membership_id)
    .insert()
    .await?;
    Ok(())
}

async fn replace_pauses_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: &PlanInput<'_>,
    plan: &Checked,
) -> laravel::Result<()> {
    tx.query("DELETE FROM case_fee_pauses WHERE firm_id=$1 AND legal_case_id=$2")
        .bind(firm_id)
        .bind(input.case_id)
        .delete()
        .await?;
    for (from, to) in &plan.pauses {
        tx.query("INSERT INTO case_fee_pauses(firm_id,legal_case_id,from_month,to_month) VALUES($1,$2,$3,$4)")
            .bind(firm_id)
            .bind(input.case_id)
            .bind(from.first_day())
            .bind(to.map(Month::first_day))
            .insert()
            .await?;
    }
    Ok(())
}

/// Takes the instalments that are on no invoice out of the plan and writes the new ones. The old rows stay, because a
/// cancelled invoice may still name them.
async fn replace_instalments_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: &PlanInput<'_>,
    plan: &Checked,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE case_fee_instalments part SET removed_at=now()
         WHERE part.firm_id=$1 AND part.legal_case_id=$2 AND part.removed_at IS NULL
           AND NOT EXISTS(SELECT 1 FROM invoice_items ii
             WHERE ii.firm_id=part.firm_id AND ii.fee_instalment_id=part.id AND ii.reservation_active)",
    )
    .bind(firm_id)
    .bind(input.case_id)
    .update()
    .await?;
    for (due_on, amount_cents) in &plan.instalments {
        tx.query(
            "INSERT INTO case_fee_instalments(firm_id,legal_case_id,due_on,amount_cents,created_by) VALUES($1,$2,$3,$4,$5)",
        )
        .bind(firm_id)
        .bind(input.case_id)
        .bind(*due_on)
        .bind(*amount_cents)
        .bind(input.membership_id)
        .insert()
        .await?;
    }
    Ok(())
}
