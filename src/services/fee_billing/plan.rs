use std::collections::BTreeSet;

use laravel::db::{self, Transaction};
use laravel::time::civil::Date;
use serde_json::json;

use super::book::FeeBook;
use super::instalments::Instalment;
use super::load::book_tx;
use super::month::Month;
use super::replan::{Refusal, Replan, Said};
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
    /// The versions of the replaced fixed fees of which nobody will charge what has no instalment.
    pub given_up_rests: &'a [i32],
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
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date();
    if book.revision != input.revision || !shows_open_instalments(&book, today, input.open_instalments) {
        return Err(outdated());
    }
    if !book.asks_events() {
        return Err(laravel::abort(404));
    }
    check_months(&book, today, plan)?;
    let said = Said {
        given_up: input.given_up,
        given_up_rests: input.given_up_rests,
        instalments: &plan.instalments,
        charged_before_cents: input.charged_before_cents,
    };
    let replan = book.replan(today, &said).map_err(refused)?;
    store_plan_tx(tx, firm_id, input, (plan, book.newest_version(), today)).await?;
    replace_pauses_tx(tx, firm_id, input, plan).await?;
    store_charged_before_tx(tx, firm_id, input, &replan).await?;
    remove_instalments_tx(tx, firm_id, (&replan.removed, false)).await?;
    remove_instalments_tx(tx, firm_id, (input.given_up, true)).await?;
    add_instalments_tx(tx, firm_id, input, (&replan.added, false)).await?;
    add_instalments_tx(tx, firm_id, input, (&replan.added_given_up, true)).await?;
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

fn refused(refusal: Refusal) -> laravel::Error {
    let text = match refusal {
        Refusal::Outdated => return outdated(),
        Refusal::NotInForce => "O honorário em vigor não tem parcelas.".to_owned(),
        Refusal::KeptTooMuch => {
            "As parcelas que já têm uma parte cobrada passam do valor combinado. Diga, no evento ou \
             na prestação de contas, que aquela cobrança é um valor à parte, e planeje de novo."
                .to_owned()
        }
        Refusal::Total { planned, left } => format!(
            "As parcelas somam {}, e falta cobrar {} do valor combinado.",
            Money::brl(planned).format_pt_br(),
            Money::brl(left).format_pt_br()
        ),
    };
    field_error("instalments", &text)
}

/// A monthly fee needs its first month, which is not before the agreement.
fn check_months(book: &FeeBook, today: Date, plan: &Checked) -> laravel::Result<()> {
    if book.agreed(today).monthly_cents > 0 && plan.first_month.is_none() {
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

async fn store_plan_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: &PlanInput<'_>,
    (plan, version, today): (&Checked, i32, Date),
) -> laravel::Result<()> {
    tx.query(
        "INSERT INTO case_fee_plans(firm_id,legal_case_id,first_month,last_month,agreement_version,updated_by,saved_on)
         VALUES($1,$2,$3,$4,$5,$6,$7)
         ON CONFLICT(firm_id,legal_case_id) DO UPDATE SET first_month=EXCLUDED.first_month,
           last_month=EXCLUDED.last_month,agreement_version=EXCLUDED.agreement_version,
           saved_on=EXCLUDED.saved_on,updated_by=EXCLUDED.updated_by,updated_at=now(),revision=case_fee_plans.revision+1",
    )
    .bind(firm_id)
    .bind(input.case_id)
    .bind(plan.first_month.map(Month::first_day))
    .bind(plan.last_month.map(Month::first_day))
    .bind(version)
    .bind(input.membership_id)
    .bind(today)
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

/// What was typed is of the planned fee. What was typed for another one stays.
async fn store_charged_before_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: &PlanInput<'_>,
    replan: &Replan,
) -> laravel::Result<()> {
    for version in &replan.typed_versions {
        tx.query("DELETE FROM case_fee_charged_before WHERE firm_id=$1 AND legal_case_id=$2 AND agreement_version=$3")
            .bind(firm_id)
            .bind(input.case_id)
            .bind(*version)
            .delete()
            .await?;
    }
    let Some(version) = replan.version.filter(|_| input.charged_before_cents > 0) else {
        return Ok(());
    };
    tx.query(
        "INSERT INTO case_fee_charged_before(firm_id,legal_case_id,agreement_version,amount_cents)
         VALUES($1,$2,$3,$4)",
    )
    .bind(firm_id)
    .bind(input.case_id)
    .bind(version)
    .bind(input.charged_before_cents)
    .insert()
    .await?;
    Ok(())
}

/// The rows stay, because a cancelled invoice may still name them, and one that was given up counts as done.
async fn remove_instalments_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    (ids, given_up): (&[i64], bool),
) -> laravel::Result<()> {
    for id in ids {
        tx.query(
            "UPDATE case_fee_instalments SET removed_at=now(),given_up=$3
             WHERE firm_id=$1 AND id=$2 AND removed_at IS NULL",
        )
        .bind(firm_id)
        .bind(*id)
        .bind(given_up)
        .update()
        .await?;
    }
    Ok(())
}

async fn add_instalments_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: &PlanInput<'_>,
    (parts, given_up): (&[Instalment], bool),
) -> laravel::Result<()> {
    for part in parts {
        tx.query(
            "INSERT INTO case_fee_instalments(firm_id,legal_case_id,agreement_version,client_contact_id,number,total,
               due_on,amount_cents,created_by,given_up,removed_at)
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,CASE WHEN $10 THEN now() END)",
        )
        .bind(firm_id)
        .bind(input.case_id)
        .bind(part.version)
        .bind(part.client_id)
        .bind(part.number)
        .bind(part.total)
        .bind(part.due_on)
        .bind(part.amount_cents)
        .bind(input.membership_id)
        .bind(given_up)
        .insert()
        .await?;
    }
    Ok(())
}
