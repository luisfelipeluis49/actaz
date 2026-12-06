use laravel::crypt;
use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE firm_memories
            ADD COLUMN title_encrypted TEXT,
            ADD COLUMN legal_case_id BIGINT REFERENCES legal_cases(id) ON DELETE SET NULL",
    )
    .statement()
    .await?;

    let rows: Vec<(i64, String)> = tx.query("SELECT id, title FROM firm_memories").select_as().await?;
    for (id, title) in rows {
        let encrypted = crypt::encrypt_string(&title)?;
        tx.query("UPDATE firm_memories SET title_encrypted = $1 WHERE id = $2")
            .bind(encrypted)
            .bind(id)
            .update()
            .await?;
    }

    for sql in [
        "ALTER TABLE firm_memories
            ALTER COLUMN title_encrypted SET NOT NULL,
            DROP COLUMN title",
        "CREATE INDEX firm_memories_firm_case
            ON firm_memories (firm_id, legal_case_id)
            WHERE legal_case_id IS NOT NULL",
        "CREATE TABLE agent_tool_call_sources (
            firm_id BIGINT NOT NULL,
            tool_call_id BIGINT NOT NULL,
            run_id BIGINT NOT NULL,
            source_type TEXT NOT NULL CHECK (source_type IN ('vault_document','legal_case','publication','firm_memory')),
            source_id BIGINT NOT NULL,
            legal_case_id BIGINT,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            PRIMARY KEY (firm_id, tool_call_id, source_type, source_id),
            FOREIGN KEY (firm_id, tool_call_id) REFERENCES agent_tool_calls(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, run_id) REFERENCES agent_runs(firm_id, id) ON DELETE RESTRICT
        )",
        "CREATE INDEX agent_tool_call_sources_lookup
            ON agent_tool_call_sources (firm_id, source_type, source_id, run_id)",
        "CREATE TRIGGER agent_tool_call_sources_append_only
            BEFORE UPDATE OR DELETE ON agent_tool_call_sources
            FOR EACH ROW EXECUTE FUNCTION agent_tool_call_cases_append_only()",
        "CREATE TRIGGER agent_tool_call_sources_no_truncate
            BEFORE TRUNCATE ON agent_tool_call_sources
            FOR EACH STATEMENT EXECUTE FUNCTION agent_tool_call_cases_append_only()",
        "ALTER TABLE agent_proposals
            ADD COLUMN payload_hash CHAR(64)",
        "CREATE UNIQUE INDEX agent_proposals_run_kind_hash_unique
            ON agent_proposals (firm_id, run_id, kind, payload_hash)
            WHERE payload_hash IS NOT NULL",
    ] {
        tx.query(sql).statement().await?;
    }

    Ok(())
}
