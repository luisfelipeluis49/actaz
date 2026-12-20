use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE case_act_explanations (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            legal_case_id BIGINT NOT NULL REFERENCES legal_cases(id) ON DELETE CASCADE,
            contact_id BIGINT NULL REFERENCES contacts(id) ON DELETE SET NULL,
            source_kind VARCHAR(24) NOT NULL
                CHECK (source_kind IN ('publication', 'process_movement')),
            source_id BIGINT NOT NULL,
            act_kind VARCHAR(32) NOT NULL
                CHECK (act_kind IN (
                    'citacao', 'audiencia', 'sentenca', 'transito',
                    'despacho', 'decisao', 'publicacao', 'movimentacao'
                )),
            act_date DATE NULL,
            structured_facts_json_encrypted TEXT NOT NULL,
            draft_text_encrypted TEXT NOT NULL,
            approved_text_encrypted TEXT NULL,
            status VARCHAR(24) NOT NULL DEFAULT 'draft'
                CHECK (status IN ('draft', 'approved', 'sent', 'rejected')),
            used_fallback BOOLEAN NOT NULL DEFAULT FALSE,
            guard_rejected_tokens_json JSONB NOT NULL DEFAULT '[]'::jsonb,
            model_name VARCHAR(120) NULL,
            portal_visible BOOLEAN NOT NULL DEFAULT FALSE,
            whatsapp_sent_at TIMESTAMPTZ NULL,
            whatsapp_channel_mode VARCHAR(32) NULL
                CHECK (whatsapp_channel_mode IS NULL OR whatsapp_channel_mode IN ('session_24h', 'utility_template')),
            generated_by_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            approved_by_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            approved_at TIMESTAMPTZ NULL,
            rejected_by_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            rejected_at TIMESTAMPTZ NULL,
            revision BIGINT NOT NULL DEFAULT 1,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            UNIQUE (firm_id, source_kind, source_id)
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX case_act_explanations_firm_case_status_idx
         ON case_act_explanations (firm_id, legal_case_id, status)",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE INDEX case_act_explanations_firm_case_portal_idx
         ON case_act_explanations (firm_id, legal_case_id, portal_visible)",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE INDEX case_act_explanations_firm_contact_idx
         ON case_act_explanations (firm_id, contact_id)",
    )
    .statement()
    .await?;
    Ok(())
}
