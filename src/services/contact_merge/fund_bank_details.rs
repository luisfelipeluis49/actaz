//! The bank details for paying a client's own money back.

use laravel::db::Transaction;
use serde_json::json;

use super::{Ids, Moved};

/// The target keeps its own details; it gets those of the source only when it has none.
pub(super) async fn move_fund_bank_details(
    tx: &mut Transaction<'_>,
    ids: Ids,
    moved: &mut Moved,
) -> laravel::Result<()> {
    let Ids {
        firm_id,
        source_id,
        target_id,
    } = ids;
    let fund_bank_detail_moved = tx
        .query("SELECT EXISTS(SELECT 1 FROM client_fund_bank_details WHERE firm_id=$1 AND contact_id=$2)")
        .bind(firm_id)
        .bind(source_id)
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    tx.query(
        "INSERT INTO client_fund_bank_details(firm_id,contact_id,details_encrypted,updated_at)
            SELECT firm_id,$3,details_encrypted,now() FROM client_fund_bank_details WHERE firm_id=$1 AND contact_id=$2
            ON CONFLICT(firm_id,contact_id) DO NOTHING",
    )
    .bind(firm_id)
    .bind(source_id)
    .bind(target_id)
    .insert()
    .await?;
    tx.query("DELETE FROM client_fund_bank_details WHERE firm_id=$1 AND contact_id=$2")
        .bind(firm_id)
        .bind(source_id)
        .delete()
        .await?;
    moved.insert(
        "client_fund_bank_details".into(),
        json!(i64::from(fund_bank_detail_moved)),
    );
    Ok(())
}
