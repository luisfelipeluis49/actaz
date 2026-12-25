//! No encrypted column of the database is forgotten in the rotation: a new one fails here until a stage reads it.

use std::sync::{Arc, Mutex};

use laravel::db;
use laravel::testing::prelude::*;

use super::app_with_previous_key;

/// Encrypted columns whose name does not end in `_encrypted`. A new one of these must be added by hand.
const OTHER_NAMES: [(&str, &str); 39] = [
    ("conflict_clearances", "justification"),
    ("contact_consents", "ip_address"),
    ("contact_consents", "user_agent"),
    ("contact_interactions", "summary"),
    ("contacts", "description"),
    ("contacts", "subject"),
    ("court_credentials", "login"),
    ("court_credentials", "notes"),
    ("court_credentials", "password"),
    ("crm_conflict_records", "opposing_parties"),
    ("crm_conflict_records", "opposing_party_names"),
    ("crm_conflict_records", "subject_document"),
    ("crm_conflict_records", "subject_name"),
    ("domicilio_communications", "content"),
    ("domicilio_communications", "source_process"),
    ("domicilio_credentials", "secret"),
    ("domicilio_openings", "cpf"),
    ("domicilio_representatives", "cpf"),
    ("filing_credentials", "wrapped_dek"),
    ("filing_member_cpfs", "cpf"),
    ("filing_proofs", "protocol_number"),
    ("filing_proofs", "return_reason"),
    ("finance_entries", "description"),
    ("finance_titles", "description"),
    ("firm_certificates", "wrapped_dek"),
    ("frequent_opposing_parties", "document"),
    ("frequent_opposing_parties", "reason"),
    ("invoice_items", "description"),
    ("invoice_items", "member_name_snapshot"),
    ("invoices", "service_description"),
    ("legal_cases", "sealed_text"),
    ("legal_cases", "secrecy_lift_decision"),
    ("opportunity_opposing_parties", "document"),
    ("proposal_templates", "defaults"),
    ("proposals", "issuance"),
    ("proposals", "terms"),
    ("publication_revisions", "sealed_payload"),
    ("publications", "sealed_content"),
    ("time_entries", "description"),
];

/// Not encrypted with the key of the application: the data key of the document encrypts the title, and the rotation
/// wraps that key again.
const UNDER_A_DATA_KEY: (&str, &str) = ("vault_documents", "title_encrypted");

/// The words of each statement that is sent from here on.
fn record_statements() -> Arc<Mutex<Vec<Vec<String>>>> {
    let statements = Arc::new(Mutex::new(Vec::new()));
    let sent = statements.clone();
    db::listen(move |query| sent.lock().unwrap().push(words(&query.sql)));
    statements
}

fn words(sql: &str) -> Vec<String> {
    sql.to_lowercase()
        .split(|letter: char| !letter.is_alphanumeric() && letter != '_')
        .filter(|word| !word.is_empty())
        .map(str::to_string)
        .collect()
}

/// Whether the statement reads this column from this table. Every stage selects its columns, also from an empty table.
fn reads(statement: &[String], table: &str, column: &str) -> bool {
    statement.iter().any(|word| word == column)
        && statement
            .windows(2)
            .any(|pair| matches!(pair[0].as_str(), "from" | "join") && pair[1] == table)
}

#[laravel::test(app = app_with_previous_key)]
async fn the_rotation_reads_every_encrypted_column(app: Application) -> laravel::Result<()> {
    let mut columns = db::query!(
        r"SELECT table_name::text, column_name::text FROM information_schema.columns
          WHERE table_schema = 'public' AND column_name LIKE '%\_encrypted' AND data_type <> 'boolean'
          ORDER BY 1, 2"
    )
    .select_as::<(String, String)>()
    .await?;
    assert!(columns.len() > 100, "only {} encrypted columns found", columns.len());
    columns.retain(|(table, column)| (table.as_str(), column.as_str()) != UNDER_A_DATA_KEY);
    columns.extend(OTHER_NAMES.map(|(table, column)| (table.to_string(), column.to_string())));

    let statements = record_statements();
    app.command("sealed:rotate-keys").await.assert_exit_code(0);

    let statements = statements.lock().unwrap();
    let forgotten: Vec<String> = columns
        .iter()
        .filter(|(table, column)| !statements.iter().any(|sql| reads(sql, table, column)))
        .map(|(table, column)| format!("{table}.{column}"))
        .collect();
    assert!(
        forgotten.is_empty(),
        "sealed:rotate-keys never reads {}: add a stage for each (src/console/sealed_keys.rs)",
        forgotten.join(", ")
    );
    Ok(())
}
