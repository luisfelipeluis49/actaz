use laravel::db::Transaction;

/// Which request a client answered with a file in the portal (#519). Only the portal upload sets it: it is the proof
/// that the client sent the file, which neither `document_requirements.vault_document_id` (staff can link a document of
/// the firm there) nor a missing `uploaded_by_id` gives.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE vault_documents ADD COLUMN portal_requirement_id BIGINT NULL",
        "ALTER TABLE vault_documents ADD CONSTRAINT vault_documents_portal_requirement_firm_fk
             FOREIGN KEY (firm_id, portal_requirement_id) REFERENCES document_requirements(firm_id, id)
             ON DELETE SET NULL (portal_requirement_id)",
        "CREATE INDEX vault_documents_portal_requirement_idx ON vault_documents (firm_id, portal_requirement_id)
             WHERE portal_requirement_id IS NOT NULL",
        // Uploads made before this column, from the log entry the portal wrote for each of them.
        "UPDATE vault_documents d SET portal_requirement_id = r.id
         FROM portal_audit_logs l
         JOIN document_requirements r ON r.firm_id = l.firm_id AND r.id = (l.metadata->>'requirement_id')::bigint
         WHERE l.action = 'portal.document.uploaded' AND d.firm_id = l.firm_id
           AND d.id = (l.metadata->>'vault_document_id')::bigint AND d.uploaded_by_id IS NULL",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}
