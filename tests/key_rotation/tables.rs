//! One row of each table that is rotated with SQL of its own and has no other rotation test.

use app::support::blind_index::cnj_index;
use app::support::cnj::CnjNumber;
use laravel::crypt::Encrypted;
use laravel::db;
use laravel::testing::prelude::*;

use super::{app_with_previous_key, member, previous};

/// A case number, because the Domicílio table computes its index from the text.
const TEXT: &str = "1000123-35.2024.8.26.0100";

/// Rows that the tables point to. `$1` is the firm.
const PARENTS: [&str; 6] = [
    "INSERT INTO contacts (firm_id, name, contact_type, status, source, created_at, updated_at)
     VALUES ($1, 'Empresa Teste', 'client', 'active', 'manual', now(), now())",
    "INSERT INTO legal_cases (firm_id, title, status, created_at, updated_at)
     VALUES ($1, 'Processo de teste', 'active', now(), now())",
    "INSERT INTO domicilio_clients (firm_id, contact_id, cnpj, legal_name)
     SELECT $1, max(id), '12345678000195', 'Empresa Teste' FROM contacts WHERE firm_id = $1",
    "INSERT INTO signature_requests (firm_id, vault_version_number, pre_sign_sha256) VALUES ($1, 1, repeat('a', 64))",
    // Erased, because its keys are rotated with the Vault and not here.
    "INSERT INTO vault_documents (firm_id, title_encrypted, kind, disk, storage_path, data_key_encrypted, mime_type,
         size_bytes, sha256, deleted_at, erased_at)
     VALUES ($1, '', 'other', 'vault', 'erased/rotation', '', 'application/pdf', 1, repeat('a', 64), now(), now())",
    "INSERT INTO vault_document_versions (firm_id, document_id, version_number, disk, storage_path, data_key_encrypted,
         mime_type, size_bytes, sha256, erased_at)
     SELECT firm_id, id, 1, disk, storage_path, '', mime_type, size_bytes, sha256, now()
     FROM vault_documents WHERE firm_id = $1 AND storage_path = 'erased/rotation'",
];

struct Table {
    name: &'static str,
    /// `$1` is the firm and `$2` the value under the previous key.
    insert: &'static str,
    /// One row for each encrypted column.
    read: &'static str,
    values: usize,
}

const TABLES: [Table; 15] = [
    Table {
        name: "domicilio_representatives",
        insert: "INSERT INTO domicilio_representatives (firm_id, domicilio_client_id, user_id, cpf, cpf_hint)
                 SELECT $1, max(c.id), (SELECT min(user_id) FROM firm_user WHERE firm_id = $1), $2, '25'
                 FROM domicilio_clients c WHERE c.firm_id = $1",
        read: "SELECT cpf FROM domicilio_representatives WHERE firm_id = $1",
        values: 1,
    },
    Table {
        name: "domicilio_credentials",
        insert: "INSERT INTO domicilio_credentials (firm_id, domicilio_client_id, secret)
                 SELECT $1, max(id), $2 FROM domicilio_clients WHERE firm_id = $1",
        read: "SELECT secret FROM domicilio_credentials WHERE firm_id = $1",
        values: 1,
    },
    Table {
        name: "domicilio_communications",
        insert:
            "INSERT INTO domicilio_communications (firm_id, domicilio_client_id, source_id, source_process, content,
                     communication_type, sent_on, portal_status, last_seen_at)
                 SELECT $1, max(id), 'origem-1', $2, $2, 'Citação', '2026-12-01', 'pendente', now()
                 FROM domicilio_clients WHERE firm_id = $1",
        read: "SELECT unnest(ARRAY[source_process, content]) FROM domicilio_communications WHERE firm_id = $1",
        values: 2,
    },
    Table {
        name: "domicilio_openings",
        insert: "INSERT INTO domicilio_openings (firm_id, domicilio_client_id, domicilio_communication_id, cpf,
                     client_cnpj, source_id, communication_type, opened_at_utc, court_local_at, court_time_zone,
                     court_local_date, result, confirmation_text)
                 SELECT $1, max(domicilio_client_id), max(id), $2, '12345678000195', 'origem-1', 'Citação', now(),
                     '2026-12-01T10:00:00', 'America/Sao_Paulo', '2026-12-01', 'opened', 'Confirmo'
                 FROM domicilio_communications WHERE firm_id = $1",
        read: "SELECT cpf FROM domicilio_openings WHERE firm_id = $1",
        values: 1,
    },
    Table {
        name: "break_glass_requests",
        insert: "INSERT INTO break_glass_requests
                     (firm_id, legal_case_id, requester_user_id, justification_encrypted, decision_note_encrypted)
                 SELECT $1, max(id), (SELECT min(user_id) FROM firm_user WHERE firm_id = $1), $2, $2
                 FROM legal_cases WHERE firm_id = $1",
        read: "SELECT unnest(ARRAY[justification_encrypted, decision_note_encrypted])
               FROM break_glass_requests WHERE firm_id = $1",
        values: 2,
    },
    Table {
        name: "security_incidents",
        insert: "INSERT INTO security_incidents (firm_id, title, incident_type, detected_at, systems_affected,
                     data_categories_affected, severity, containment_measures_encrypted)
                 VALUES ($1, 'Teste', 'outro', now(), 'ERP', 'Nenhuma', 'baixo', $2)",
        read: "SELECT containment_measures_encrypted FROM security_incidents WHERE firm_id = $1",
        values: 1,
    },
    Table {
        name: "security_incident_events",
        insert: "INSERT INTO security_incident_events (firm_id, incident_id, event_type, summary_encrypted)
                 SELECT $1, max(id), 'created', $2 FROM security_incidents WHERE firm_id = $1",
        read: "SELECT summary_encrypted FROM security_incident_events WHERE firm_id = $1",
        values: 1,
    },
    Table {
        name: "data_subject_requests",
        insert:
            "INSERT INTO data_subject_requests (firm_id, contact_id, request_type, channel, received_on, due_on, status,
                     identity_verification_method_encrypted, decision_reason_encrypted, response_text_encrypted,
                     interim_response_encrypted, interim_response_sent_at)
                 SELECT $1, max(id), 'eliminacao', 'manual', '2026-12-01', '2026-12-16', 'em_analise', $2, $2, $2, $2, now()
                 FROM contacts WHERE firm_id = $1",
        read: "SELECT unnest(ARRAY[identity_verification_method_encrypted, decision_reason_encrypted,
                   response_text_encrypted, interim_response_encrypted])
               FROM data_subject_requests WHERE firm_id = $1",
        values: 4,
    },
    Table {
        name: "lgpd_governance_records",
        insert: "INSERT INTO lgpd_governance_records (firm_id, notes_encrypted) VALUES ($1, $2)",
        read: "SELECT notes_encrypted FROM lgpd_governance_records WHERE firm_id = $1",
        values: 1,
    },
    Table {
        name: "whatsapp_connections",
        insert: "INSERT INTO whatsapp_connections
                     (firm_id, waba_id, phone_number_id, access_token_encrypted, verify_token_encrypted)
                 VALUES ($1, 'waba-1', 'phone-1', $2, $2)",
        read: "SELECT unnest(ARRAY[access_token_encrypted, verify_token_encrypted])
               FROM whatsapp_connections WHERE firm_id = $1",
        values: 2,
    },
    Table {
        name: "signature_signers",
        insert: "INSERT INTO signature_signers (firm_id, request_id, position, name_encrypted, email_encrypted)
                 SELECT $1, max(id), 1, $2, $2 FROM signature_requests WHERE firm_id = $1",
        read: "SELECT unnest(ARRAY[name_encrypted, email_encrypted]) FROM signature_signers WHERE firm_id = $1",
        values: 2,
    },
    Table {
        name: "finance_accounts",
        insert: "INSERT INTO finance_accounts (firm_id, kind, name, opening_balance_cents, opened_on,
                     account_number_encrypted, pix_key_encrypted)
                 VALUES ($1, 'banco', 'Conta da chave antiga', 0, '2027-01-01', $2, $2)",
        read: "SELECT unnest(ARRAY[account_number_encrypted, pix_key_encrypted])
               FROM finance_accounts WHERE firm_id = $1 AND name = 'Conta da chave antiga'",
        values: 2,
    },
    Table {
        name: "frequent_opposing_parties",
        insert: "INSERT INTO frequent_opposing_parties
                     (firm_id, name, name_key, document, document_index, reason, marked_by_user_id)
                 VALUES ($1, 'Empresa Teste', 'empresa teste', $2, repeat('a', 64), $2,
                     (SELECT min(user_id) FROM firm_user WHERE firm_id = $1))",
        read: "SELECT unnest(ARRAY[reason, document]) FROM frequent_opposing_parties WHERE firm_id = $1",
        values: 2,
    },
    Table {
        name: "finance_month_closures",
        insert: "INSERT INTO finance_month_closures (firm_id, month, recognition, income_cents, expense_cents,
                     reopened_at, reopen_reason_encrypted)
                 VALUES ($1, '2026-11-01', 'caixa', 0, 0, now(), $2)",
        read: "SELECT reopen_reason_encrypted FROM finance_month_closures WHERE firm_id = $1",
        values: 1,
    },
    Table {
        name: "portal_document_releases",
        insert: "INSERT INTO portal_document_releases (firm_id, public_id, legal_case_id, contact_id,
                     vault_document_id, version_number, name_encrypted, released_at)
                 SELECT $1, 'rotation', max(c.id), (SELECT max(id) FROM contacts WHERE firm_id = $1),
                     (SELECT max(id) FROM vault_documents WHERE firm_id = $1), 1, $2, now()
                 FROM legal_cases c WHERE c.firm_id = $1",
        read: "SELECT name_encrypted FROM portal_document_releases WHERE firm_id = $1",
        values: 1,
    },
];

async fn insert_rows(firm_id: i64) -> laravel::Result<()> {
    let old = previous(TEXT)?;
    db::transaction(async |tx| {
        for parent in PARENTS {
            tx.query(parent).bind(firm_id).insert().await?;
        }
        for table in &TABLES {
            tx.query(table.insert).bind(firm_id).bind(&old).insert().await?;
        }
        Ok(())
    })
    .await
}

async fn values(table: &Table, firm_id: i64) -> laravel::Result<Vec<Encrypted<String>>> {
    db::transaction(async |tx| {
        tx.query(table.read)
            .bind(firm_id)
            .select_as::<Encrypted<String>>()
            .await
    })
    .await
}

#[laravel::test(app = app_with_previous_key)]
async fn every_table_ends_under_the_current_key(app: Application) -> laravel::Result<()> {
    let firm_id = member().await?.firm_id;
    insert_rows(firm_id).await?;
    for table in &TABLES {
        let before = values(table, firm_id).await?;
        assert_eq!(before.len(), table.values, "{}", table.name);
        assert!(before.iter().all(Encrypted::uses_previous_key), "{}", table.name);
    }

    app.command("sealed:rotate-keys").await.assert_exit_code(0);

    for table in &TABLES {
        let after = values(table, firm_id).await?;
        assert_eq!(after.len(), table.values, "{}", table.name);
        for value in after {
            assert_eq!(value.as_str(), TEXT, "{}", table.name);
            assert!(
                !value.uses_previous_key(),
                "{} is still under the previous key",
                table.name
            );
        }
    }
    let index = db::query!("SELECT case_number_index FROM domicilio_communications WHERE firm_id = {firm_id}")
        .scalar::<String>()
        .await?;
    let number = CnjNumber::parse(TEXT).expect("a case number");
    assert_eq!(index, Some(cnj_index(firm_id, &number)?));
    Ok(())
}
