use laravel::db::Transaction;

/// Assistant step types `agenda` and `atendimento`, the actions that create appointments, contact
/// interactions and time entries, and contacts as a source of a tool call (#393).
///
/// The constraints are dropped without `IF EXISTS`: a wrong name must fail here, not leave the old
/// rule in place next to the new one.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE agent_subtasks
         DROP CONSTRAINT agent_subtasks_agent_type_check,
         ADD CONSTRAINT agent_subtasks_agent_type_check CHECK (
             agent_type IN (
                 'processo', 'prazos', 'financeiro', 'documentos', 'agenda', 'atendimento',
                 'revisao_contratual', 'resposta_lgpd', 'resumo_publicacoes'
             )
         )",
    )
    .statement()
    .await?;

    tx.query(
        "ALTER TABLE agent_proposals
         DROP CONSTRAINT agent_proposals_agent_type_check,
         ADD CONSTRAINT agent_proposals_agent_type_check CHECK (
             agent_type IN (
                 'processo', 'prazos', 'financeiro', 'documentos', 'agenda', 'atendimento',
                 'revisao_contratual', 'resposta_lgpd', 'resumo_publicacoes'
             )
         ),
         DROP CONSTRAINT agent_proposals_kind_check,
         ADD CONSTRAINT agent_proposals_kind_check CHECK (
             kind IN (
                 'create_task', 'save_vault_draft', 'propose_memory', 'importar_arquivo_externo',
                 'create_appointment', 'register_interaction', 'log_time_entry'
             )
         )",
    )
    .statement()
    .await?;

    // Linking contacts lets erasure and contact merge reach the runs that read a contact.
    tx.query(
        "ALTER TABLE agent_tool_call_sources
         DROP CONSTRAINT agent_tool_call_sources_source_type_check,
         ADD CONSTRAINT agent_tool_call_sources_source_type_check CHECK (
             source_type IN ('vault_document', 'legal_case', 'publication', 'firm_memory', 'contact')
         )",
    )
    .statement()
    .await?;
    Ok(())
}
