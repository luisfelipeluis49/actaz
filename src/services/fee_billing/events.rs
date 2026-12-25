use laravel::db::Transaction;
use laravel::time::civil::Date;

use super::book::{FIXED, MONTHLY, Month};
use super::load::book_tx;
use crate::services::crm_funnel::field_error;

/// Refuses the receivable of a fee event when an invoice already charges the same month or the same part of a fixed
/// fee. The other way around, [`FeeBook`](super::FeeBook) leaves out what an event charged. The caller holds the
/// firm's lock.
pub(crate) async fn ensure_event_is_new_tx(
    tx: &mut Transaction<'_>,
    (firm_id, event_id): (i64, i64),
) -> laravel::Result<()> {
    let event = tx
        .query(
            "SELECT e.legal_case_id,a.fee_kind,a.amount_cents,e.recognition_on,e.amount_cents FROM case_fee_events e
             JOIN case_fee_agreements a ON a.firm_id=e.firm_id AND a.id=e.agreement_id
             WHERE e.firm_id=$1 AND e.id=$2 AND e.event_kind='contratual' AND a.fee_kind IN ($3,$4)",
        )
        .bind(firm_id)
        .bind(event_id)
        .bind(MONTHLY)
        .bind(FIXED)
        .select_one_as::<(i64, String, i64, Date, i64)>()
        .await?;
    let Some((case_id, kind, agreed, recognised, amount)) = event else {
        return Ok(());
    };
    let book = book_tx(tx, firm_id, case_id).await?;
    let month = Month::of(recognised);
    if kind == MONTHLY && book.billed_months.contains(&month) {
        let label = month.label();
        return Err(field_error(
            "stage",
            &format!("A mensalidade de {label} já está em uma fatura. Cancele a fatura ou este lançamento."),
        ));
    }
    let billed = book.instalments.iter().filter(|part| book.is_billed(part));
    let on_invoices: i64 = billed.map(|part| part.amount_cents).sum();
    if kind == FIXED && on_invoices > 0 && on_invoices + book.charged_outside() + amount > agreed {
        return Err(field_error(
            "stage",
            "As faturas deste processo já cobram parte do honorário fixo. Com este lançamento, o total passaria do valor combinado.",
        ));
    }
    Ok(())
}
