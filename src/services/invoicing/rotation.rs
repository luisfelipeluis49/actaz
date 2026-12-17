use laravel::crypt::{self, Encrypted};
use laravel::db::{self};

use super::StoredInvoiceText;

pub async fn rotate_encrypted_text() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        tx.query("SELECT set_config('actaz.invoice_key_rotation','on',true)").statement().await?;
        let rows=tx.query("SELECT id,firm_id,free_text_encrypted FROM invoices WHERE free_text_encrypted IS NOT NULL ORDER BY id FOR UPDATE")
            .select_as::<StoredInvoiceText>().await?;
        let mut changed=0;
        for row in rows {
            if let Some(value)=row.free_text_encrypted && value.uses_previous_key() {
                let encrypted=crypt::encrypt_string(value.as_str())?;
                tx.query("UPDATE invoices SET free_text_encrypted=$1 WHERE firm_id=$2 AND id=$3")
                    .bind(encrypted).bind(row.firm_id).bind(row.id).update().await?;
                changed+=1;
            }
        }
        let cancellation_reasons=tx.query("SELECT id,firm_id,cancellation_reason_encrypted FROM invoices WHERE cancellation_reason_encrypted IS NOT NULL ORDER BY id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>)>().await?;
        for (invoice_id,invoice_firm_id,reason) in cancellation_reasons {
            if reason.uses_previous_key() {
                let encrypted=crypt::encrypt_string(reason.as_str())?;
                tx.query("UPDATE invoices SET cancellation_reason_encrypted=$1 WHERE firm_id=$2 AND id=$3")
                    .bind(encrypted).bind(invoice_firm_id).bind(invoice_id).update().await?;
                changed+=1;
            }
        }
        let items=tx.query("SELECT ii.id,ii.firm_id,ii.description FROM invoice_items ii ORDER BY ii.id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>)>().await?;
        for (item_id,item_firm_id,description) in items {
            if description.uses_previous_key() {
                let encrypted=crypt::encrypt_string(description.as_str())?;
                tx.query("UPDATE invoice_items SET description=$1 WHERE firm_id=$2 AND id=$3")
                    .bind(encrypted).bind(item_firm_id).bind(item_id).update().await?;
                changed+=1;
            }
        }
        let member_names=tx.query("SELECT id,firm_id,member_name_snapshot FROM invoice_items WHERE member_name_snapshot IS NOT NULL ORDER BY id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>)>().await?;
        for (item_id,item_firm_id,name) in member_names {
            if name.uses_previous_key() {
                let encrypted=crypt::encrypt_string(name.as_str())?;
                tx.query("UPDATE invoice_items SET member_name_snapshot=$1 WHERE firm_id=$2 AND id=$3")
                    .bind(encrypted).bind(item_firm_id).bind(item_id).update().await?;
                changed+=1;
            }
        }
        let descriptions=tx.query("SELECT id,firm_id,service_description FROM invoices WHERE service_description IS NOT NULL ORDER BY id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>)>().await?;
        for (invoice_id,invoice_firm_id,description) in descriptions {
            if description.uses_previous_key() {
                let encrypted=crypt::encrypt_string(description.as_str())?;
                tx.query("UPDATE invoices SET service_description=$1 WHERE firm_id=$2 AND id=$3")
                    .bind(encrypted).bind(invoice_firm_id).bind(invoice_id).update().await?;
                changed+=1;
            }
        }
        let xmls=tx.query("SELECT id,firm_id,nsfe_xml_encrypted FROM invoices WHERE nsfe_xml_encrypted IS NOT NULL ORDER BY id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>)>().await?;
        for (invoice_id,invoice_firm_id,xml) in xmls {
            if xml.uses_previous_key() {
                let encrypted=crypt::encrypt_string(xml.as_str())?;
                tx.query("UPDATE invoices SET nsfe_xml_encrypted=$1 WHERE firm_id=$2 AND id=$3")
                    .bind(encrypted).bind(invoice_firm_id).bind(invoice_id).update().await?;
                changed+=1;
            }
        }
        Ok(changed)
    }).await
}
