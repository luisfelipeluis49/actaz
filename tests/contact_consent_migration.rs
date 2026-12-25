use app::models::{Contact, Firm};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::{crypt, db};

#[path = "../database/migrations/2026_12_04_000500_create_contact_consents.rs"]
mod contact_consents;

#[path = "../database/migrations/2026_12_04_000600_create_contact_interactions.rs"]
mod contact_interactions;

/// The test harness starts on the latest schema; these statements restore the legacy shape.
const LEGACY_SHAPE_SQL: &[&str] = &[
    "DROP TABLE IF EXISTS deadline_changes",
    "DROP TABLE IF EXISTS firm_certificate_usage_logs",
    "DROP FUNCTION IF EXISTS reject_firm_certificate_usage_log_mutation()",
    "DROP TABLE IF EXISTS nfse_documents",
    "DROP TABLE IF EXISTS firm_certificates",
    "DROP TABLE IF EXISTS firm_nfse_settings",
    "DROP TABLE IF EXISTS case_act_explanations",
    "DROP TABLE IF EXISTS federal_norm_revisions",
    "DROP FUNCTION IF EXISTS prevent_federal_norm_revision_update()",
    "DROP TABLE IF EXISTS federal_norm_articles",
    "DROP TABLE IF EXISTS federal_norms",
    "DROP TABLE IF EXISTS legal_authority_revisions",
    "DROP TABLE IF EXISTS legal_authorities",
    "DROP TABLE IF EXISTS certificate_usage_logs",
    "DROP FUNCTION IF EXISTS reject_certificate_usage_log_mutation()",
    "DROP TABLE IF EXISTS filing_member_cpfs",
    "DROP TABLE IF EXISTS filing_credentials",
    "DROP TABLE IF EXISTS filing_attempts",
    "DROP TABLE IF EXISTS filing_package_attachments",
    "DROP TABLE IF EXISTS filing_packages",
    "DROP TABLE IF EXISTS publication_watchlist_hits",
    "DROP TABLE IF EXISTS publication_watchlists",
    "DROP TABLE IF EXISTS scheduled_report_runs",
    "DROP TABLE IF EXISTS scheduled_report_recipients",
    "DROP TABLE IF EXISTS scheduled_reports",
    "DROP TABLE IF EXISTS marketing_inquiries",
    "DROP TABLE IF EXISTS outbound_webhook_deliveries",
    "DROP TABLE IF EXISTS outbound_webhooks",
    "DROP TABLE IF EXISTS personal_access_tokens",
    "DROP TABLE IF EXISTS process_movements",
    "DROP TABLE IF EXISTS process_monitors",
    "DROP TABLE IF EXISTS contact_match_keys",
    "DROP TABLE IF EXISTS signature_events",
    "DROP TABLE IF EXISTS signature_signers",
    "DROP TABLE IF EXISTS signature_requests",
    "DROP FUNCTION IF EXISTS reject_signature_event_mutation()",
    "DROP TABLE IF EXISTS document_obligation_alerts",
    "DROP TABLE IF EXISTS document_obligation_events",
    "DROP TABLE IF EXISTS document_obligations",
    "DROP TABLE IF EXISTS lgpd_governance_records",
    "DROP TABLE IF EXISTS security_incident_events",
    "DROP FUNCTION IF EXISTS reject_security_incident_event_mutation()",
    "DROP TABLE IF EXISTS security_incidents",
    "DROP TABLE IF EXISTS export_logs",
    "DROP TABLE IF EXISTS login_attempts",
    "DROP TABLE IF EXISTS user_two_factor",
    "DROP TABLE IF EXISTS firm_security_policies",
    "DROP TABLE IF EXISTS notification_preferences",
    "DROP TABLE IF EXISTS in_app_notifications",
    "DROP TABLE IF EXISTS break_glass_requests",
    "DROP TABLE IF EXISTS confidential_access_logs",
    "DROP FUNCTION IF EXISTS reject_confidential_access_log_mutation()",
    "DROP TABLE IF EXISTS data_subject_request_events",
    "DROP FUNCTION IF EXISTS reject_data_subject_request_event_mutation()",
    "DROP TABLE IF EXISTS data_subject_requests",
    "DROP TABLE IF EXISTS whatsapp_hourly_turn_caps",
    "DROP TABLE channel_capture_hourly_caps",
    "DROP TABLE channel_capture_entries",
    "DROP TABLE whatsapp_messages",
    "DROP TABLE whatsapp_threads",
    "DROP TABLE portal_document_releases",
    "DROP TABLE portal_invoice_releases",
    "DROP TRIGGER vault_documents_end_portal_release ON vault_documents",
    "DROP FUNCTION end_portal_release_of_document()",
    "DROP TABLE portal_sessions",
    "DROP TABLE portal_login_tokens",
    "DROP TABLE portal_accesses",
    "DROP TABLE portal_audit_logs",
    "DROP FUNCTION reject_portal_audit_log_mutation()",
    "DROP TABLE intake_checklist_items",
    "DROP TABLE intake_checklists",
    "DROP TABLE intake_checklist_templates",
    "DROP TABLE follow_ups",
    "DROP FUNCTION sync_follow_up_responsible() CASCADE",
    "DROP TRIGGER IF EXISTS contact_interactions_clear_capture_entry ON contact_interactions",
    "DROP FUNCTION IF EXISTS clear_capture_entry_interaction()",
    "DROP TABLE contact_interactions",
    "DROP TABLE agent_run_attachments",
    "DROP TABLE document_validation_results",
    "ALTER TABLE vault_documents DROP COLUMN portal_requirement_id",
    "DROP TABLE document_requirements",
    "DROP TABLE IF EXISTS document_generations",
    "DROP TABLE IF EXISTS vault_disposal_terms",
    "DROP FUNCTION IF EXISTS reject_vault_disposal_term_mutation()",
    "DROP TABLE IF EXISTS vault_disposal_request_items",
    "DROP TABLE IF EXISTS vault_disposal_requests",
    "DROP TABLE IF EXISTS vault_retention_policies",
    "DROP TABLE IF EXISTS vault_document_lifecycle_logs",
    "DROP FUNCTION IF EXISTS reject_vault_lifecycle_log_mutation()",
    "DROP TABLE IF EXISTS vault_document_versions",
    "DROP FUNCTION IF EXISTS reject_vault_document_version_mutation()",
    "DROP TABLE vault_access_logs",
    "DROP TABLE vault_documents",
    "DROP TRIGGER firm_user_clear_opportunity_assignments ON firm_user",
    "DROP TABLE conflict_clearances",
    "DROP TABLE opportunity_opposing_parties",
    "DROP TABLE proposals",
    "DROP TABLE opportunities",
    "DROP FUNCTION reject_contact_interaction_mutation()",
    "DROP TABLE contact_consents",
    "DROP FUNCTION reject_contact_consent_mutation()",
    // The legacy fixture predates invoicing and must remove its contact and time-entry links first.
    "DROP TRIGGER case_expense_reservation_agreement ON case_expenses",
    "DROP TRIGGER case_expense_client_fund_invoice_guard ON case_expenses",
    "DROP TRIGGER case_expense_client_fund_pointer_guard ON case_expenses",
    "DROP TRIGGER case_expense_client_fund_reservation_agreement ON case_expenses",
    // It takes rows of invoice_items, and the update guards of that table call it.
    "DROP FUNCTION hides_sealed_case(invoice_items, invoice_items) CASCADE",
    "DROP TABLE invoice_items",
    "DROP FUNCTION check_case_expense_reservation_from_item()",
    "DROP FUNCTION check_case_expense_reservation_from_expense()",
    "DROP FUNCTION assert_case_expense_invoice_reservation(BIGINT,BIGINT)",
    "DROP TRIGGER time_entries_invoice_guard ON time_entries",
    "DROP FUNCTION guard_invoice_time_entry()",
    "ALTER TABLE time_entries DROP CONSTRAINT time_entries_invoice_fk",
    "ALTER TABLE time_entries DROP COLUMN invoice_id",
    "ALTER TABLE case_expenses DROP CONSTRAINT case_expenses_invoice_fk, DROP COLUMN invoice_id",
    "DROP VIEW finance_accrual_movements",
    "DROP TABLE invoices",
    // The collection outbox has a firm-scoped contact foreign key and references mail_outbox.
    "DROP TABLE collection_outbox",
    "DROP TABLE IF EXISTS mail_outbox",
    // Client funds and payment contacts use the contacts composite key but are outside this legacy fixture.
    "DROP TABLE client_fund_critical_tasks",
    "DROP TABLE client_fund_bank_details",
    "DROP TABLE client_fund_receipt_reversals",
    "ALTER TABLE case_expenses DROP CONSTRAINT case_expenses_client_fund_statement_fk, DROP COLUMN client_fund_statement_id",
    "DROP TABLE client_fund_statement_reversals",
    "DROP TABLE client_fund_statement_fee_settlements",
    "DROP TABLE client_fund_statement_expenses",
    "DROP TABLE client_fund_statement_items",
    "DROP TABLE client_fund_statement_fees",
    "DROP TABLE client_fund_statements",
    "DROP TABLE client_fund_statement_counters",
    "DROP TABLE client_fund_receipts",
    "DROP TABLE fee_retention_authorizations",
    // Payment contacts were added after the legacy contact schema represented below.
    "DROP TABLE finance_contact_documents",
    "ALTER TABLE finance_charges DROP CONSTRAINT finance_charges_contact_firm_fk",
    // This legacy-migration fixture removes the contacts composite key below. Finance
    // links depend on that key in the current schema and are unrelated to this test.
    "DROP TABLE finance_title_links",
    "DROP TABLE finance_entry_links",
    // Case fee history owns contact references and must be removed before the legacy contact key.
    "DROP TABLE case_fee_event_titles",
    "DROP TABLE case_fee_event_transitions",
    "DROP TABLE case_fee_distributions",
    "DROP TABLE case_fee_reciprocal_obligations",
    "DROP TABLE case_fee_destaque_requests",
    "DROP TABLE case_fee_events",
    "DROP TABLE case_fee_instalments",
    "DROP TABLE case_fee_charged_before",
    "DROP TABLE case_fee_pauses",
    "DROP TABLE case_fee_plans",
    "DROP TABLE case_fee_agreements",
    "DROP TABLE sucumbencia_split_agreements",
    "DROP TRIGGER case_fee_title_cancel_guard ON finance_titles",
    "DROP FUNCTION case_fee_title_cancel_guard()",
    // Assistant sessions and runs may carry a contact as context (#393).
    "ALTER TABLE agent_runs DROP COLUMN contact_id",
    "ALTER TABLE agent_sessions DROP COLUMN contact_id",
    "DROP INDEX contacts_firm_recent",
    "ALTER TABLE contacts DROP CONSTRAINT contacts_firm_id_id_key, DROP COLUMN legal_basis,
                ALTER COLUMN subject TYPE VARCHAR(255)",
    "ALTER TABLE contacts RENAME COLUMN privacy_acknowledged_at TO lgpd_consent_at",
];

type Fixture = (
    i64,
    &'static str,
    &'static str,
    Option<&'static str>,
    Option<&'static str>,
);

#[laravel::test]
async fn upgrades_legacy_contacts_across_firms(app: Application) -> laravel::Result<()> {
    let firm_a = create!(Firm::factory() {}).await?;
    let firm_b = create!(Firm::factory() {}).await?;

    db::transaction(async |tx| {
        for &sql in LEGACY_SHAPE_SQL {
            tx.query(sql).statement().await?;
        }

        let inserted = insert_legacy_contacts(tx, legacy_fixtures(firm_a.id, firm_b.id)).await?;

        contact_consents::migrate(tx).await?;
        contact_interactions::migrate(tx).await?;

        for (firm_id, id, acknowledged, basis) in inserted {
            assert_contact_upgraded(tx, firm_id, id, acknowledged, basis).await?;
        }
        Ok(())
    })
    .await?;

    app.assert_database_count("contact_consents", 0).await;
    Ok(())
}

fn legacy_fixtures(firm_a: i64, firm_b: i64) -> [Fixture; 5] {
    [
        (
            firm_a,
            "lead",
            "website_form",
            Some("2026-12-01T10:00:00Z"),
            Some("lgpd_7_v"),
        ),
        (
            firm_b,
            "lead",
            "website_chatbot",
            Some("2026-12-02T11:00:00Z"),
            Some("lgpd_7_v"),
        ),
        (firm_b, "lead", "manual", Some("2026-12-01T09:00:00Z"), None),
        (firm_a, "client", "manual", None, Some("lgpd_7_v")),
        (firm_b, "lead", "website_form", None, None),
    ]
}

type Inserted = (i64, i64, Option<&'static str>, Option<&'static str>);

async fn insert_legacy_contacts(
    tx: &mut db::Transaction<'_>,
    fixtures: [Fixture; 5],
) -> laravel::Result<Vec<Inserted>> {
    let mut inserted = Vec::new();
    for (firm_id, kind, source, acknowledged, basis) in fixtures {
        let id = tx
            .query(
                "INSERT INTO contacts (firm_id, contact_type, status, source, name, subject, description,
                        lgpd_consent_at, created_at, updated_at)
                        VALUES ($1, $2, 'new', $3, 'Legacy intake', 'Legacy subject',
                                'Legacy description', $4::timestamptz, now(), now()) RETURNING id",
            )
            .bind(firm_id)
            .bind(kind)
            .bind(source)
            .bind(acknowledged)
            .scalar::<i64>()
            .await?
            .unwrap();
        inserted.push((firm_id, id, acknowledged, basis));
    }
    Ok(inserted)
}

async fn assert_contact_upgraded(
    tx: &mut db::Transaction<'_>,
    firm_id: i64,
    id: i64,
    acknowledged: Option<&str>,
    basis: Option<&str>,
) -> laravel::Result<()> {
    let acknowledgment_preserved = tx
        .query(
            "SELECT privacy_acknowledged_at IS NOT DISTINCT FROM $3::timestamptz
                        FROM contacts WHERE firm_id = $1 AND id = $2",
        )
        .bind(firm_id)
        .bind(id)
        .bind(acknowledged)
        .scalar::<bool>()
        .await?;
    assert_eq!(acknowledgment_preserved, Some(true));

    let contact = Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::id.eq(id))
        .first_or_fail()
        .await?;
    assert_eq!(contact.legal_basis.as_deref(), basis);
    assert_eq!(contact.subject.as_deref().map(String::as_str), Some("Legacy subject"));
    assert_eq!(
        contact.description.as_deref().map(String::as_str),
        Some("Legacy description")
    );
    assert_columns_encrypted(tx, firm_id, id).await
}

async fn assert_columns_encrypted(tx: &mut db::Transaction<'_>, firm_id: i64, id: i64) -> laravel::Result<()> {
    for (sql, plaintext) in [
        (
            "SELECT subject FROM contacts WHERE firm_id = $1 AND id = $2",
            "Legacy subject",
        ),
        (
            "SELECT description FROM contacts WHERE firm_id = $1 AND id = $2",
            "Legacy description",
        ),
    ] {
        let ciphertext = tx.query(sql).bind(firm_id).bind(id).scalar::<String>().await?.unwrap();
        assert_eq!(crypt::decrypt_string(&ciphertext)?, plaintext);
    }
    Ok(())
}
