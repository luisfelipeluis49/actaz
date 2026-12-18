//! Database optimisation (2026-12-17).
//!
//! Foreign keys whose parent rows the app deletes get an index on the referencing columns. Without one, every
//! deleted parent makes PostgreSQL scan the child table: deleting 2,000 WhatsApp threads with 500k messages took
//! 1.3 s, and 54 ms with the index. FKs to `users` and `firm_user` are left out: those rows are only deleted when a
//! never-accepted invite is cancelled.
//!
//! Six indexes duplicated another index on the same columns; each one dropped here backs no foreign key.

use laravel::db::Transaction;

const FK_INDEXES: [&str; 26] = [
    "CREATE INDEX legal_cases_contact_id_fk_idx ON legal_cases (contact_id)", // deleting contacts (contact erasure)
    "CREATE INDEX domicilio_clients_contact_id_fk_idx ON domicilio_clients (contact_id)", // deleting contacts (contact erasure)
    "CREATE INDEX invoices_firm_id_client_contact_id_fk_idx ON invoices (firm_id, client_contact_id)", // deleting contacts (contact erasure)
    "CREATE INDEX collection_outbox_firm_id_contact_id_fk_idx ON collection_outbox (firm_id, contact_id)", // deleting contacts (contact erasure)
    "CREATE INDEX case_fee_agreements_firm_id_client_contact_id_fk_idx ON case_fee_agreements (firm_id, client_contact_id)", // deleting contacts (contact erasure)
    "CREATE INDEX case_fee_events_firm_id_client_contact_id_fk_idx ON case_fee_events (firm_id, client_contact_id)", // deleting contacts (contact erasure)
    "CREATE INDEX case_fee_events_firm_id_opposing_contact_id_fk_idx ON case_fee_events (firm_id, opposing_contact_id)", // deleting contacts (contact erasure)
    "CREATE INDEX case_fee_reciprocal_obligations_client_fk_idx ON case_fee_reciprocal_obligations (firm_id, client_contact_id)", // deleting contacts (contact erasure)
    "CREATE INDEX finance_charges_firm_id_contact_id_fk_idx ON finance_charges (firm_id, contact_id)", // deleting contacts (contact erasure)
    "CREATE INDEX fee_retention_authorizations_firm_id_contact_id_fk_idx ON fee_retention_authorizations (firm_id, contact_id)", // deleting contacts (contact erasure)
    "CREATE INDEX client_fund_statements_firm_id_contact_id_fk_idx ON client_fund_statements (firm_id, contact_id)", // deleting contacts (contact erasure)
    "CREATE INDEX vault_documents_firm_id_contact_id_fk_idx ON vault_documents (firm_id, contact_id)", // deleting contacts (contact erasure)
    "CREATE INDEX document_obligations_firm_id_contact_id_fk_idx ON document_obligations (firm_id, contact_id)", // deleting contacts (contact erasure)
    "CREATE INDEX domicilio_communications_task_id_fk_idx ON domicilio_communications (task_id)", // deleting tasks (task deletion)
    "CREATE INDEX client_fund_critical_tasks_task_id_fk_idx ON client_fund_critical_tasks (task_id)", // deleting tasks (task deletion)
    "CREATE INDEX data_subject_requests_correction_task_id_fk_idx ON data_subject_requests (correction_task_id)", // deleting tasks (task deletion)
    "CREATE INDEX contact_interactions_summary_cleared_by_fk_idx ON contact_interactions (firm_id, contact_id, summary_cleared_by_id)", // deleting contact_consents (contact erasure)
    "CREATE INDEX follow_ups_firm_id_contact_id_opportunity_id_fk_idx ON follow_ups (firm_id, contact_id, opportunity_id)", // deleting opportunities (opportunity deletion)
    "CREATE INDEX intake_checklists_firm_id_contact_id_opportunity_id_fk_idx ON intake_checklists (firm_id, contact_id, opportunity_id)", // deleting opportunities (opportunity deletion)
    "CREATE INDEX time_entries_firm_id_invoice_id_fk_idx ON time_entries (firm_id, invoice_id)", // deleting invoices (draft invoice deletion)
    "CREATE INDEX channel_capture_entries_portal_requirement_id_fk_idx ON channel_capture_entries (portal_requirement_id)", // deleting document_requirements (requirement deletion)
    "CREATE INDEX whatsapp_messages_thread_id_fk_idx ON whatsapp_messages (thread_id)", // deleting whatsapp_threads (WhatsApp retention purge)
    "CREATE INDEX channel_capture_entries_whatsapp_thread_id_fk_idx ON channel_capture_entries (whatsapp_thread_id)", // deleting whatsapp_threads (WhatsApp retention purge)
    "CREATE INDEX document_obligations_firm_id_renewed_from_id_fk_idx ON document_obligations (firm_id, renewed_from_id)", // deleting document_obligations (retention purge of obligations)
    "CREATE INDEX document_obligation_events_obligation_id_fk_idx ON document_obligation_events (obligation_id)", // deleting document_obligations (retention purge of obligations)
    "CREATE INDEX document_obligation_alerts_obligation_id_fk_idx ON document_obligation_alerts (obligation_id)", // deleting document_obligations (retention purge of obligations)
];

const DROPS: [&str; 6] = [
    "DROP INDEX contacts_conflict_screening", // same columns as contacts_firm_id_id_key
    "DROP INDEX legal_cases_conflict_screening", // same columns as legal_cases_firm_id_id_finance_unique
    "ALTER TABLE legal_cases DROP CONSTRAINT legal_cases_firm_id_id_unique", // same as legal_cases_firm_id_id_finance_unique, no FK uses it
    "ALTER TABLE firm_user DROP CONSTRAINT firm_user_firm_id_id_unique", // same as firm_user_firm_id_id_key, no FK uses it
    "ALTER TABLE opportunities DROP CONSTRAINT opportunities_firm_id_id_key", // same as opportunities_firm_id_id_unique, no FK uses it
    "DROP INDEX case_expense_payment_links_expense", // same columns as case_expense_payment_links_firm_id_expense_id_entry_id_key
];

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for statement in FK_INDEXES.into_iter().chain(DROPS) {
        tx.query(statement).statement().await?;
    }
    Ok(())
}
