use laravel::db::Transaction;

/// What staff released to the client in the portal, one row for each document and each invoice (#519, ADR 0058). A row
/// means "released"; taking it back deletes the row, so nothing comes back by itself.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for sql in [
        DOCUMENT_RELEASES,
        "CREATE INDEX portal_document_releases_contact_idx ON portal_document_releases (firm_id, contact_id)",
        "CREATE INDEX portal_document_releases_case_idx ON portal_document_releases (firm_id, legal_case_id)",
        INVOICE_RELEASES,
        END_RELEASES_FUNCTION,
        END_RELEASES_TRIGGER,
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

/// `version_number` is the version the client gets, also when the firm adds a newer one. `public_id` is random: it is
/// the only id of a release in an address. `announced_by_mail_id` is the e-mail in `mail_outbox` that told the client;
/// without one nobody told them yet.
const DOCUMENT_RELEASES: &str = "CREATE TABLE portal_document_releases (
    id BIGSERIAL PRIMARY KEY,
    firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
    public_id VARCHAR(32) NOT NULL UNIQUE,
    legal_case_id BIGINT NOT NULL,
    contact_id BIGINT NOT NULL,
    vault_document_id BIGINT NOT NULL,
    version_number INTEGER NOT NULL,
    name_encrypted TEXT NOT NULL,
    released_by_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
    released_at TIMESTAMPTZ NOT NULL,
    announced_by_mail_id BIGINT NULL,
    first_downloaded_at TIMESTAMPTZ NULL,
    UNIQUE (firm_id, vault_document_id),
    FOREIGN KEY (firm_id, legal_case_id) REFERENCES legal_cases(firm_id, id) ON DELETE CASCADE,
    FOREIGN KEY (firm_id, contact_id) REFERENCES contacts(firm_id, id) ON DELETE CASCADE,
    FOREIGN KEY (firm_id, vault_document_id) REFERENCES vault_documents(firm_id, id) ON DELETE CASCADE,
    FOREIGN KEY (firm_id, vault_document_id, version_number)
        REFERENCES vault_document_versions(firm_id, document_id, version_number) ON DELETE CASCADE
)";

/// The client is the one on the invoice, so the row does not repeat it.
const INVOICE_RELEASES: &str = "CREATE TABLE portal_invoice_releases (
    id BIGSERIAL PRIMARY KEY,
    firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
    public_id VARCHAR(32) NOT NULL UNIQUE,
    invoice_id BIGINT NOT NULL,
    released_by_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
    released_at TIMESTAMPTZ NOT NULL,
    announced_by_mail_id BIGINT NULL,
    UNIQUE (firm_id, invoice_id),
    FOREIGN KEY (firm_id, invoice_id) REFERENCES invoices(firm_id, id) ON DELETE CASCADE
)";

/// A document is restricted, removed, erased or moved in many places. Its release ends here, whatever changed it.
const END_RELEASES_FUNCTION: &str = "CREATE FUNCTION end_portal_release_of_document() RETURNS trigger AS $$
    BEGIN
        WITH ended AS (
            DELETE FROM portal_document_releases
            WHERE firm_id = NEW.firm_id AND vault_document_id = NEW.id
            RETURNING firm_id, contact_id, legal_case_id, vault_document_id
        )
        INSERT INTO portal_audit_logs (firm_id, contact_id, legal_case_id, action, metadata)
        SELECT firm_id, contact_id, legal_case_id, 'portal.document.release_ended',
               jsonb_build_object('vault_document_id', vault_document_id)
        FROM ended;
        RETURN NULL;
    END;
    $$ LANGUAGE plpgsql";

const END_RELEASES_TRIGGER: &str = "CREATE TRIGGER vault_documents_end_portal_release
    AFTER UPDATE OF confidentiality_level, deleted_at, erased_at, legal_case_id ON vault_documents
    FOR EACH ROW
    WHEN (NEW.confidentiality_level <> 'normal' OR NEW.deleted_at IS NOT NULL OR NEW.erased_at IS NOT NULL
          OR NEW.legal_case_id IS DISTINCT FROM OLD.legal_case_id)
    EXECUTE FUNCTION end_portal_release_of_document()";
