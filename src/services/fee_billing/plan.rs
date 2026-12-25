use std::collections::BTreeSet;

use laravel::db::{self, Transaction};
use laravel::time::civil::Date;
use serde_json::json;

use super::book::FeeBook;
use super::instalments::Hold;
use super::load::book_tx;
use super::month::Month;
use super::terms::InForce;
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
    /// The instalments that the page showed as open. Another list means that one of them was billed or freed since.
    pub open_instalments: &'a [i64],
    /// What takes their place. The others stay as they are.
    pub instalments: Vec<PlannedInstalment<'a>>,
    /// Instalments of an earlier fee that are not to be charged any more.
    pub given_up: &'a [i64],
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
    let mut book = book_tx(tx, firm_id, input.case_id).await?;
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date();
    if book.revision != input.revision || !shows_open_instalments(&book, today, input.open_instalments) {
        return Err(outdated());
    }
    if !book.asks_events() {
        return Err(laravel::abort(404));
    }
    give_up(&mut book, today, input.given_up)?;
    let agreed = book.agreed(today);
    check_months(&book, agreed, plan)?;
    // What a person types now is about the fee in force.
    let with_input = FeeBook {
        charged_before_cents: input.charged_before_cents,
        charged_before_version: agreed.fixed_version,
        ..book.clone()
    };
    check_total(&with_input, today, plan)?;
    store_plan_tx(tx, firm_id, input, (plan, agreed)).await?;
    replace_pauses_tx(tx, firm_id, input, plan).await?;
    let old: Vec<i64> = book.editable_instalments(today).map(|part| part.id).collect();
    remove_instalments_tx(tx, firm_id, old.iter().chain(input.given_up)).await?;
    add_instalments_tx(tx, (firm_id, &book), input, (plan, agreed)).await?;
    audit_tx(tx, firm_id, input).await
}

async fn audit_tx(tx: &mut Transaction<'_>, firm_id: i64, input: &PlanInput<'_>) -> laravel::Result<()> {
    tx.query(
        "INSERT INTO activity_log(firm_id,user_id,action,subject_type,subject_id,metadata,created_at)
              VALUES($1,$2,'finance.case_fee_plan.saved','LegalCase',$3,$4,now())",
    )
    .bind(firm_id)
    .bind(input.actor_id)
    .bind(input.case_id)
    .bind(json!({"revision":input.revision + 1}))
    .insert()
    .await?;
    Ok(())
}

fn outdated() -> laravel::Error {
    field_error(
        "revision",
        "Outra pessoa alterou esta cobrança. Atualize a página e confira antes de salvar.",
    )
}

fn shows_open_instalments(book: &FeeBook, today: Date, shown: &[i64]) -> bool {
    let open: BTreeSet<i64> = book.editable_instalments(today).map(|part| part.id).collect();
    open == shown.iter().copied().collect()
}

/// Takes out of the book what a person gives up of an earlier fee. Nothing that is charged, also in part, can go.
fn give_up(book: &mut FeeBook, today: Date, given_up: &[i64]) -> laravel::Result<()> {
    let earlier = |id: &i64| {
        let part = book.instalments.iter().find(|part| part.id == *id);
        part.is_some_and(|part| book.hold(part, today) == Hold::Earlier)
    };
    if !given_up.iter().all(earlier) {
        return Err(outdated());
    }
    book.instalments.retain(|part| !given_up.contains(&part.id));
    Ok(())
}

/// A monthly fee needs its first month, which is not before the agreement.
fn check_months(book: &FeeBook, agreed: InForce, plan: &Checked) -> laravel::Result<()> {
    if agreed.monthly_cents > 0 && plan.first_month.is_none() {
        return Err(field_error("first_month", "Informe o primeiro mês a cobrar."));
    }
    let begins = book.agreed_month();
    if plan
        .first_month
        .zip(begins)
        .is_some_and(|(first, begins)| first < begins)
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
fn check_total(book: &FeeBook, today: Date, plan: &Checked) -> laravel::Result<()> {
    let planned: i64 = plan.instalments.iter().map(|part| part.1).sum();
    if !book.agreed(today).fixed {
        let open: i64 = book.editable_instalments(today).map(|part| part.amount_cents).sum();
        return if planned > open {
            Err(field_error("instalments", "O honorário em vigor não tem parcelas."))
        } else {
            Ok(())
        };
    }
    let left = book.left_to_plan(today) - book.kept_cents(today);
    if left < 0 {
        return Err(field_error(
            "instalments",
            "As parcelas que já têm uma parte cobrada passam do valor combinado. Diga, no evento ou na prestação de \
             contas, que aquela cobrança é um valor à parte, e planeje de novo.",
        ));
    }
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
    (plan, agreed): (&Checked, InForce),
) -> laravel::Result<()> {
    tx.query(
        "INSERT INTO case_fee_plans(firm_id,legal_case_id,first_month,last_month,charged_before_cents,
           charged_before_version,updated_by)
         VALUES($1,$2,$3,$4,$5,$6,$7)
         ON CONFLICT(firm_id,legal_case_id) DO UPDATE SET first_month=EXCLUDED.first_month,
           last_month=EXCLUDED.last_month,charged_before_cents=EXCLUDED.charged_before_cents,
           charged_before_version=EXCLUDED.charged_before_version,
           updated_by=EXCLUDED.updated_by,updated_at=now(),revision=case_fee_plans.revision+1",
    )
    .bind(firm_id)
    .bind(input.case_id)
    .bind(plan.first_month.map(Month::first_day))
    .bind(plan.last_month.map(Month::first_day))
    .bind(input.charged_before_cents)
    .bind(agreed.fixed_version)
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

/// The rows stay, because a cancelled invoice may still name them.
async fn remove_instalments_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    ids: impl Iterator<Item = &i64>,
) -> laravel::Result<()> {
    for id in ids {
        tx.query("UPDATE case_fee_instalments SET removed_at=now() WHERE firm_id=$1 AND id=$2 AND removed_at IS NULL")
            .bind(firm_id)
            .bind(*id)
            .update()
            .await?;
    }
    Ok(())
}

/// The instalments belong to the fee in force and to the client who agreed it, whatever changes later.
async fn add_instalments_tx(
    tx: &mut Transaction<'_>,
    (firm_id, book): (i64, &FeeBook),
    input: &PlanInput<'_>,
    (plan, agreed): (&Checked, InForce),
) -> laravel::Result<()> {
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date();
    let (numbers, total) = numbers(book, today, plan.instalments.len());
    let mut parts = plan.instalments.clone();
    parts.sort_by_key(|part| part.0);
    for ((due_on, amount_cents), number) in parts.into_iter().zip(numbers) {
        tx.query(
            "INSERT INTO case_fee_instalments(firm_id,legal_case_id,agreement_version,client_contact_id,number,total,
               due_on,amount_cents,created_by)
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
        )
        .bind(firm_id)
        .bind(input.case_id)
        .bind(agreed.fixed_version)
        .bind(agreed.fixed_client.or(book.client_id))
        .bind(number)
        .bind(total)
        .bind(due_on)
        .bind(amount_cents)
        .bind(input.membership_id)
        .insert()
        .await?;
    }
    Ok(())
}

/// The numbers of `count` new instalments, and of how many each one is. One of the same fee that stays keeps its
/// number, which the client may have read, so the new ones take only what is free.
fn numbers(book: &FeeBook, today: Date, count: usize) -> (Vec<i32>, i32) {
    let version = book.agreed(today).fixed_version;
    let own = book.instalments.iter().filter(|part| part.version == version);
    let kept: BTreeSet<i32> = own
        .filter(|part| book.hold(part, today) != Hold::Open)
        .map(|part| part.number)
        .collect();
    let free: Vec<i32> = (1..).filter(|number| !kept.contains(number)).take(count).collect();
    let highest = kept.iter().chain(&free).max().copied().unwrap_or(1);
    (free, highest)
}
