//! The case numbers that invoice items keep. The client reads a number and never the firm's own title of the case, and
//! nobody reads either of them once the case is sealed.
use laravel::db::{self, Transaction};

/// The number of each case of a draft as it is now, when the invoice is issued.
pub(super) async fn refresh_case_numbers_tx(
    tx: &mut Transaction<'_>,
    (firm_id, invoice_id): (i64, i64),
) -> laravel::Result<()> {
    tx.query(
        "UPDATE invoice_items ii
         SET case_number_snapshot=CASE WHEN lc.is_sealed THEN 'Processo restrito' ELSE lc.case_number END
         FROM legal_cases lc
         WHERE ii.firm_id=$1 AND ii.invoice_id=$2 AND ii.kind IN ('honorario','despesa')
           AND lc.firm_id=ii.firm_id AND lc.id=ii.legal_case_id_snapshot",
    )
    .bind(firm_id)
    .bind(invoice_id)
    .update()
    .await?;
    Ok(())
}

/// Takes the number of a case that was just sealed out of every invoice, also out of the issued ones.
pub async fn hide_sealed_case(firm_id: i64, case_id: i64) -> laravel::Result<()> {
    db::query!(
        "UPDATE invoice_items SET case_number_snapshot='Processo restrito'
         WHERE firm_id={firm_id} AND legal_case_id_snapshot={case_id}
           AND case_number_snapshot IS DISTINCT FROM 'Processo restrito'"
    )
    .update()
    .await?;
    Ok(())
}
