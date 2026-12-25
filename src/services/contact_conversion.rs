//! Making a lead a client without a deal won in the funnel (#519): its case already has work to bill.
use laravel::db;
use serde_json::json;

use crate::models::record_activity;

/// Makes the contact a client, on the legal basis of the engagement (LGPD art. 7º V), as when one is registered. A
/// contact that already is one stays as it is.
///
/// The status is `active`, never `converted`: only the funnel sets that one, and it takes it back when a deal is reopened.
pub async fn make_client(firm_id: i64, contact_id: i64, actor_user_id: i64) -> laravel::Result<()> {
    db::transaction(async |_| {
        let converted = db::query!(
            "UPDATE contacts SET contact_type='client', status='active', legal_basis='lgpd_7_v', updated_at=now()
             WHERE firm_id={firm_id} AND id={contact_id} AND contact_type='lead' AND anonymized_at IS NULL"
        )
        .update()
        .await?;
        if converted == 0 {
            return Ok(());
        }
        let (firm, actor, subject) = (Some(firm_id), Some(actor_user_id), Some(contact_id));
        let origin = json!({"origin": "invoicing"});
        record_activity(firm, actor, "contact.converted", Some("contact"), subject, origin).await?;
        Ok(())
    })
    .await
}
