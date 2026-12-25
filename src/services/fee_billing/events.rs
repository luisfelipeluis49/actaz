use laravel::db::Transaction;
use laravel::time::civil::Date;

use super::book::FeeBook;
use super::claims::EventTarget;
use super::load::book_tx;
use crate::services::crm_funnel::field_error;

/// Reads what a person chose for a contractual event of the case. A case with a monthly or a fixed fee needs an
/// answer; in any other case there is nothing to ask. The caller holds the firm's lock.
pub(crate) async fn chosen_target_tx(
    tx: &mut Transaction<'_>,
    (firm_id, case_id): (i64, i64),
    chosen: Option<&str>,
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
    if is_open(&book, target)? {
        return Ok(Some(target));
    }
    Err(field_error(
        "fee_target",
        "Este mês ou parcela não está em aberto. Atualize a página e escolha outro.",
    ))
}

fn is_open(book: &FeeBook, target: EventTarget) -> laravel::Result<bool> {
    let EventTarget::Fee(source) = target else {
        return Ok(true);
    };
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date();
    Ok(book.open_sources(today).iter().any(|open| open.source == source))
}

type EventRow = (i64, Option<String>, Option<Date>, Option<i64>);

/// Refuses the receivable of a fee event for a month or an instalment that an invoice or another event charges. The
/// other way around, [`FeeBook`] leaves out what an event charged. The caller holds the firm's lock.
pub(crate) async fn ensure_event_is_new_tx(
    tx: &mut Transaction<'_>,
    (firm_id, event_id): (i64, i64),
) -> laravel::Result<()> {
    let event = tx
        .query(
            "SELECT legal_case_id,fee_target,fee_month,fee_instalment_id FROM case_fee_events
             WHERE firm_id=$1 AND id=$2 AND event_kind='contratual'",
        )
        .bind(firm_id)
        .bind(event_id)
        .select_one_as::<EventRow>()
        .await?;
    let Some((case_id, kind, month, instalment)) = event else {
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
    if is_open(&book, target)? {
        return Ok(());
    }
    Err(field_error(
        "stage",
        "O mês ou a parcela deste evento já está em uma fatura ou em outro evento, ou saiu da cobrança. \
         Cancele a fatura, ou escolha outro mês ou parcela para este evento.",
    ))
}
