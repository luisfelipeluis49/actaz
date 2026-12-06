//! Expiration and obligation alerts (#68, ADR 0067): firm-scoped obligation records (contract renewals, powers of
//! attorney, certificates, payment and filing obligations), their append-only history and the per-lead-time alert
//! claims that make the daily sweep idempotent.

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE document_obligations (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            kind VARCHAR(40) NOT NULL,
            title_encrypted TEXT NOT NULL,
            notes_encrypted TEXT NULL,
            legal_case_id BIGINT NULL,
            contact_id BIGINT NULL,
            vault_document_id BIGINT NULL,
            due_on DATE NOT NULL,
            series_start_on DATE NOT NULL,
            occurrence_index INTEGER NOT NULL DEFAULT 0,
            recurrence_kind VARCHAR(16) NOT NULL DEFAULT 'none',
            recurrence_interval_days INTEGER NULL,
            recurrence_ends_on DATE NULL,
            lead_days VARCHAR(64) NOT NULL DEFAULT '30,15,7,1',
            responsible_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            status VARCHAR(16) NOT NULL DEFAULT 'aberta',
            snoozed_until DATE NULL,
            snooze_count INTEGER NOT NULL DEFAULT 0,
            renewed_from_id BIGINT NULL,
            closed_at TIMESTAMPTZ NULL,
            closed_by_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            created_by_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            updated_by_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            revision BIGINT NOT NULL DEFAULT 1,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id, id),
            CONSTRAINT document_obligations_kind_check CHECK (kind IN (
                'vencimento_documento', 'renovacao_contrato', 'validade_procuracao', 'validade_certidao',
                'obrigacao_pagamento', 'obrigacao_entrega', 'outro'
            )),
            CONSTRAINT document_obligations_status_check CHECK (status IN (
                'aberta', 'cumprida', 'renovada', 'cancelada'
            )),
            CONSTRAINT document_obligations_recurrence_check CHECK (recurrence_kind IN (
                'none', 'monthly', 'yearly', 'custom_days'
            )),
            CONSTRAINT document_obligations_custom_interval_check CHECK (
                (recurrence_kind = 'custom_days' AND recurrence_interval_days BETWEEN 1 AND 3660)
                OR (recurrence_kind <> 'custom_days' AND recurrence_interval_days IS NULL)
            ),
            CONSTRAINT document_obligations_occurrence_check CHECK (occurrence_index >= 0 AND snooze_count >= 0),
            CONSTRAINT document_obligations_case_firm_fk
                FOREIGN KEY (firm_id, legal_case_id) REFERENCES legal_cases(firm_id, id) ON DELETE SET NULL (legal_case_id),
            CONSTRAINT document_obligations_contact_firm_fk
                FOREIGN KEY (firm_id, contact_id) REFERENCES contacts(firm_id, id) ON DELETE SET NULL (contact_id),
            CONSTRAINT document_obligations_document_firm_fk
                FOREIGN KEY (firm_id, vault_document_id) REFERENCES vault_documents(firm_id, id) ON DELETE SET NULL (vault_document_id),
            CONSTRAINT document_obligations_renewed_from_firm_fk
                FOREIGN KEY (firm_id, renewed_from_id) REFERENCES document_obligations(firm_id, id) ON DELETE SET NULL (renewed_from_id)
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX document_obligations_due_idx ON document_obligations (firm_id, status, due_on)",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE INDEX document_obligations_responsible_idx ON document_obligations (firm_id, responsible_user_id, status)",
    )
    .statement()
    .await?;
    tx.query("CREATE INDEX document_obligations_case_idx ON document_obligations (firm_id, legal_case_id)")
        .statement()
        .await?;

    // History. Append-only by application convention: the only later writes are the erasure and member-removal
    // scrubs (`reason_encrypted`, `actor_user_id`, `actor_pseudonym`), which keep the event trail without the text.
    tx.query(
        "CREATE TABLE document_obligation_events (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            obligation_id BIGINT NOT NULL REFERENCES document_obligations(id) ON DELETE CASCADE,
            action VARCHAR(40) NOT NULL,
            from_status VARCHAR(16) NULL,
            to_status VARCHAR(16) NULL,
            actor_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            actor_pseudonym VARCHAR(64) NULL,
            reason_encrypted TEXT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now()
        )",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE INDEX document_obligation_events_obligation_idx ON document_obligation_events (firm_id, obligation_id, id)",
    )
    .statement()
    .await?;

    // One claim per occurrence and slot. A slot is a lead time (30, 15, 7, 1), 0 (due day) or -n (the n-th week of
    // overdue). The claim row and the notifications it creates share one transaction, so a retry or a second worker
    // finds the row and sends nothing.
    tx.query(
        "CREATE TABLE document_obligation_alerts (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            obligation_id BIGINT NOT NULL REFERENCES document_obligations(id) ON DELETE CASCADE,
            due_on DATE NOT NULL,
            slot INTEGER NOT NULL,
            recipient_count INTEGER NOT NULL DEFAULT 0,
            claimed_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id, obligation_id, due_on, slot)
        )",
    )
    .statement()
    .await?;
    Ok(())
}
