use laravel::db::Transaction;

/// A contact merge moves the portal log of the contact that goes away, so that erasing or exporting the remaining one
/// covers it (#519). Under the transaction-local `actaz.crm_merge` only `contact_id` may change.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE OR REPLACE FUNCTION reject_portal_audit_log_mutation() RETURNS TRIGGER AS $$
         BEGIN
             IF current_setting('actaz.erasure', true) = 'on'
                OR current_setting('actaz.crm_erasure', true) = 'on'
                OR current_setting('actaz.portal_key_rotation', true) = 'on' THEN
                 IF TG_OP = 'DELETE' THEN
                     RETURN OLD;
                 END IF;
                 RETURN NEW;
             END IF;
             IF TG_OP = 'UPDATE' AND current_setting('actaz.crm_merge', true) = 'on' THEN
                 IF (to_jsonb(NEW) - 'contact_id') = (to_jsonb(OLD) - 'contact_id') THEN
                     RETURN NEW;
                 END IF;
             END IF;
             RAISE EXCEPTION 'portal_audit_logs is append-only';
         END;
         $$ LANGUAGE plpgsql",
    )
    .statement()
    .await?;
    Ok(())
}
