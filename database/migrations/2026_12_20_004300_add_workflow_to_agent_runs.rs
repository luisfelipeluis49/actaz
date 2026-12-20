use laravel::db::Transaction;

/// Versioned Brazilian legal workflow audit columns on `agent_runs` and workflow subagent types on
/// `agent_subtasks` / `agent_proposals` (#218).
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE agent_runs
         ADD COLUMN workflow_key VARCHAR(48) NULL
             CHECK (workflow_key IS NULL OR workflow_key IN ('revisao_contratual', 'resposta_lgpd', 'resumo_publicacoes')),
         ADD COLUMN prompt_version VARCHAR(32) NULL,
         ADD CONSTRAINT agent_runs_workflow_version_pair CHECK (
             (workflow_key IS NULL AND prompt_version IS NULL)
             OR (workflow_key IS NOT NULL AND prompt_version IS NOT NULL)
         )",
    )
    .statement()
    .await?;

    tx.query(
        "ALTER TABLE agent_subtasks
         DROP CONSTRAINT IF EXISTS agent_subtasks_agent_type_check,
         ADD CONSTRAINT agent_subtasks_agent_type_check CHECK (
             agent_type IN (
                 'processo', 'prazos', 'financeiro', 'documentos',
                 'revisao_contratual', 'resposta_lgpd', 'resumo_publicacoes'
             )
         )",
    )
    .statement()
    .await?;

    tx.query(
        "ALTER TABLE agent_proposals
         DROP CONSTRAINT IF EXISTS agent_proposals_agent_type_check,
         ADD CONSTRAINT agent_proposals_agent_type_check CHECK (
             agent_type IN (
                 'processo', 'prazos', 'financeiro', 'documentos',
                 'revisao_contratual', 'resposta_lgpd', 'resumo_publicacoes'
             )
         )",
    )
    .statement()
    .await?;
    Ok(())
}
