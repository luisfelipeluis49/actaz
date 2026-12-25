use laravel::db::Transaction;
use laravel::time::civil::Date;

use super::book::FeeBook;
use super::claims::EventTarget;
use super::load::book_tx;
use crate::services::crm_funnel::field_error;
use crate::support::money::Money;

/// Reads what a person chose for an amount that a fee event or a statement charges. A case with a monthly or a fixed fee needs an
/// answer; in any other case there is nothing to ask. The caller holds the firm's lock.
pub(crate) async fn chosen_target_tx(
    tx: &mut Transaction<'_>,
    (firm_id, case_id): (i64, i64),
    (chosen, amount_cents): (Option<&str>, i64),
) -> laravel::Result<Option<EventTarget>> {
    let book = book_tx(tx, firm_id, case_id).await?;
    if !book.asks_events() {
        return Ok(None);
    }
    let target = chosen.and_then(EventTarget::parse).ok_or_else(|| {
        field_error(
            "fee_target",
            "Diga a que mês ou parcela este valor se refere, ou que é um valor à parte.",
        )
    })?;
    let closed = "Este mês ou parcela não está em aberto. Atualize a página e escolha outro.";
    check_rest(&book, target, amount_cents, ("fee_target", closed))?;
    Ok(Some(target))
}

/// The month or the instalment is open, and the amount is not more than what is left of it. What passes it would be
/// charged for nothing, or for another month that the queue offers again.
fn check_rest(
    book: &FeeBook,
    target: EventTarget,
    amount_cents: i64,
    (field, closed): (&str, &str),
) -> laravel::Result<()> {
    let EventTarget::Fee(source) = target else {
        return Ok(());
    };
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date();
    let open = book.open_sources(today).into_iter().find(|open| open.source == source);
    let rest = open.ok_or_else(|| field_error(field, closed))?.amount_cents;
    if amount_cents <= rest {
        return Ok(());
    }
    let text = format!(
        "Este valor passa do que falta deste mês ou parcela ({}). Se ele paga mais de um, escolha “Nenhum: é um valor \
         à parte” e tire esses meses da cobrança com uma pausa, ou as parcelas com “Já cobrado fora daqui”.",
        Money::brl(rest).format_pt_br()
    );
    Err(field_error(field, &text))
}

type EventRow = (i64, Option<String>, Option<Date>, Option<i64>, i64);

/// Refuses the receivable of a fee event for a month or an instalment that an invoice or another event charges. The
/// other way around, [`FeeBook`] leaves out what an event charged. The caller holds the firm's lock.
pub(crate) async fn ensure_event_is_new_tx(
    tx: &mut Transaction<'_>,
    (firm_id, event_id): (i64, i64),
) -> laravel::Result<()> {
    let event = tx
        .query(
            "SELECT legal_case_id,fee_target,fee_month,fee_instalment_id,amount_cents FROM case_fee_events
             WHERE firm_id=$1 AND id=$2 AND event_kind='contratual'",
        )
        .bind(firm_id)
        .bind(event_id)
        .select_one_as::<EventRow>()
        .await?;
    let Some((case_id, kind, month, instalment, amount_cents)) = event else {
        return Ok(());
    };
    let book = book_tx(tx, firm_id, case_id).await?;
    if !book.asks_events() {
        return Ok(());
    }
    let Some(target) = EventTarget::stored(kind.as_deref(), month, instalment) else {
        return Err(field_error(
            "stage",
            "Diga antes a que mês ou parcela este valor se refere.",
        ));
    };
    let closed = "O mês ou a parcela deste evento já está em uma fatura, em outro evento ou em uma prestação de contas, ou \
         saiu da cobrança. Cancele a fatura, ou escolha outro mês ou parcela para este evento.";
    check_rest(&book, target, amount_cents, ("stage", closed))
}
