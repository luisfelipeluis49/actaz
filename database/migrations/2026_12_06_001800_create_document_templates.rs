use laravel::db::AnyTransaction;

/// Document templates and the clause library with immutable versioning (#66, ADR 0066).
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // 1. Clause library: the clause row holds mutable metadata; every content edit is a new immutable version.
    tx.query(
        "CREATE TABLE document_clauses (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id),
            category VARCHAR(40) NOT NULL,
            title VARCHAR(200) NOT NULL,
            tags VARCHAR(300) NOT NULL DEFAULT '',
            applies_to VARCHAR(120) NULL,
            active BOOLEAN NOT NULL DEFAULT TRUE,
            current_version_id BIGINT NULL,
            revision BIGINT NOT NULL DEFAULT 1,
            created_by_id BIGINT NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            CONSTRAINT document_clauses_firm_id_unique UNIQUE (firm_id, id)
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE TABLE document_clause_versions (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id),
            clause_id BIGINT NOT NULL,
            version_number INTEGER NOT NULL,
            category VARCHAR(40) NOT NULL,
            title VARCHAR(200) NOT NULL,
            tags VARCHAR(300) NOT NULL DEFAULT '',
            applies_to VARCHAR(120) NULL,
            body TEXT NOT NULL,
            change_note VARCHAR(500) NULL,
            created_by_id BIGINT NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            CONSTRAINT document_clause_versions_number_unique UNIQUE (clause_id, version_number),
            CONSTRAINT document_clause_versions_clause_fk FOREIGN KEY (firm_id, clause_id)
                REFERENCES document_clauses(firm_id, id),
            CONSTRAINT document_clause_versions_body_size CHECK (char_length(body) <= 20000)
        )",
    )
    .statement()
    .await?;

    tx.query(
        "ALTER TABLE document_clauses
         ADD CONSTRAINT document_clauses_current_version_fk FOREIGN KEY (current_version_id)
             REFERENCES document_clause_versions(id) DEFERRABLE INITIALLY DEFERRED,
         ADD CONSTRAINT document_clauses_category_check CHECK (category IN (
             'honorarios', 'confidencialidade', 'foro', 'rescisao', 'lgpd', 'procuracao', 'outros'))",
    )
    .statement()
    .await?;

    // 2. Templates: mutable header with a pointer to the published version (unpublishing clears the pointer).
    tx.query(
        "CREATE TABLE document_templates (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id),
            name VARCHAR(200) NOT NULL,
            document_type VARCHAR(40) NOT NULL,
            restricted BOOLEAN NOT NULL DEFAULT FALSE,
            published_version_id BIGINT NULL,
            revision BIGINT NOT NULL DEFAULT 1,
            created_by_id BIGINT NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            CONSTRAINT document_templates_firm_id_unique UNIQUE (firm_id, id),
            CONSTRAINT document_templates_document_type_check CHECK (document_type IN (
                'contract', 'petition', 'power_of_attorney', 'evidence', 'receipt', 'other'))
        )",
    )
    .statement()
    .await?;

    // 3. Immutable template versions. `source` is the pt-BR template text; `clause_refs` pins the clause versions.
    tx.query(
        "CREATE TABLE document_template_versions (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id),
            template_id BIGINT NOT NULL,
            version_number INTEGER NOT NULL,
            source TEXT NOT NULL,
            required_fields TEXT NOT NULL DEFAULT '[]',
            clause_refs TEXT NOT NULL DEFAULT '[]',
            change_note VARCHAR(500) NULL,
            created_by_id BIGINT NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            CONSTRAINT document_template_versions_number_unique UNIQUE (template_id, version_number),
            CONSTRAINT document_template_versions_template_fk FOREIGN KEY (firm_id, template_id)
                REFERENCES document_templates(firm_id, id),
            CONSTRAINT document_template_versions_source_size CHECK (char_length(source) <= 65536)
        )",
    )
    .statement()
    .await?;

    tx.query(
        "ALTER TABLE document_templates
         ADD CONSTRAINT document_templates_published_version_fk FOREIGN KEY (published_version_id)
             REFERENCES document_template_versions(id) DEFERRABLE INITIALLY DEFERRED",
    )
    .statement()
    .await?;

    // 4. Append-only publication history (publish / unpublish), so unpublishing keeps history.
    tx.query(
        "CREATE TABLE document_template_publications (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id),
            template_id BIGINT NOT NULL,
            version_id BIGINT NULL,
            action VARCHAR(20) NOT NULL CHECK (action IN ('publicado', 'despublicado')),
            actor_user_id BIGINT NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            CONSTRAINT document_template_publications_template_fk FOREIGN KEY (firm_id, template_id)
                REFERENCES document_templates(firm_id, id)
        )",
    )
    .statement()
    .await?;

    // 5. Generation records: reproducible drafts. Field values are encrypted (APP_KEY) and scrubbed on erasure.
    //    No foreign key to vault_documents or contacts, so disposal and erasure never block on this table.
    tx.query(
        "CREATE TABLE document_generations (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id),
            request_id VARCHAR(64) NOT NULL,
            template_id BIGINT NOT NULL,
            template_version_id BIGINT NOT NULL,
            clause_version_ids TEXT NOT NULL DEFAULT '[]',
            legal_case_id BIGINT NULL,
            contact_id BIGINT NULL,
            vault_document_id BIGINT NULL,
            values_encrypted TEXT NULL,
            created_by_id BIGINT NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            scrubbed_at TIMESTAMPTZ NULL,
            CONSTRAINT document_generations_request_unique UNIQUE (firm_id, request_id),
            CONSTRAINT document_generations_request_size CHECK (char_length(request_id) BETWEEN 8 AND 64)
        )",
    )
    .statement()
    .await?;

    tx.query("CREATE INDEX document_generations_contact_idx ON document_generations (firm_id, contact_id)")
        .statement()
        .await?;

    tx.query("CREATE INDEX document_generations_vault_idx ON document_generations (firm_id, vault_document_id)")
        .statement()
        .await?;

    // 6. Append-only guard for clause and template versions and publication history.
    tx.query(
        "CREATE FUNCTION reject_document_template_history_mutation() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
            RAISE EXCEPTION 'document template history is append-only';
         END;
         $$",
    )
    .statement()
    .await?;

    // Literal statements per table: the migration runner only accepts static SQL.
    tx.query(
        "CREATE TRIGGER document_clause_versions_no_mutation
         BEFORE UPDATE OR DELETE ON document_clause_versions
         FOR EACH ROW EXECUTE FUNCTION reject_document_template_history_mutation()",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE TRIGGER document_clause_versions_no_truncate
         BEFORE TRUNCATE ON document_clause_versions
         FOR EACH STATEMENT EXECUTE FUNCTION reject_document_template_history_mutation()",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE TRIGGER document_template_versions_no_mutation
         BEFORE UPDATE OR DELETE ON document_template_versions
         FOR EACH ROW EXECUTE FUNCTION reject_document_template_history_mutation()",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE TRIGGER document_template_versions_no_truncate
         BEFORE TRUNCATE ON document_template_versions
         FOR EACH STATEMENT EXECUTE FUNCTION reject_document_template_history_mutation()",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE TRIGGER document_template_publications_no_mutation
         BEFORE UPDATE OR DELETE ON document_template_publications
         FOR EACH ROW EXECUTE FUNCTION reject_document_template_history_mutation()",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE TRIGGER document_template_publications_no_truncate
         BEFORE TRUNCATE ON document_template_publications
         FOR EACH STATEMENT EXECUTE FUNCTION reject_document_template_history_mutation()",
    )
    .statement()
    .await?;

    // 7. Permissions: modelos.gerir (manage templates and clauses), modelos.usar (generate drafts).
    tx.query(
        "INSERT INTO permissions (key, area, description, created_at, updated_at)
         VALUES
            ('modelos.gerir', 'law', 'Criar, editar e publicar modelos de documentos e cláusulas', now(), now()),
            ('modelos.usar', 'law', 'Gerar minutas a partir de modelos publicados', now(), now())
         ON CONFLICT (key) DO NOTHING",
    )
    .statement()
    .await?;

    tx.query(
        "INSERT INTO profile_permission (profile_id, permission_id)
         SELECT pr.id, pe.id
         FROM profiles pr
         JOIN permissions pe ON (pe.key = 'modelos.gerir' AND pr.name IN ('Administrator', 'AutonomousLawyer'))
                             OR (pe.key = 'modelos.usar' AND pr.name IN ('Administrator', 'AutonomousLawyer', 'SupervisedLawyer'))
         ON CONFLICT (profile_id, permission_id) DO NOTHING",
    )
    .statement()
    .await?;

    Ok(())
}
