use app::models::{Contact, DocumentRequirement, LegalCase, PortalAccess, User};
use app::services::contact_merge::CONTACT_REFERENCES;
use app::services::portal;
use laravel::db::{self, AssertSqlSafe, query};
use laravel::model::create;
use laravel::testing::prelude::*;

use super::{member, merge, seed};

/// Columns that point at `contacts`: by foreign key, or by name in a table that keeps none (an audit log).
const SCHEMA_REFERENCES: &str = "SELECT DISTINCT c.relname::text, a.attname::text
    FROM pg_attribute a
    JOIN pg_class c ON c.oid = a.attrelid AND c.relkind IN ('r', 'p')
    JOIN pg_namespace n ON n.oid = c.relnamespace AND n.nspname = 'public'
    WHERE a.attnum > 0 AND NOT a.attisdropped AND c.relname <> 'contacts'
      AND (a.attname LIKE '%contact_id' OR EXISTS (
          SELECT 1 FROM pg_constraint k
          JOIN unnest(k.conkey, k.confkey) AS pair(source_column, target_column) ON pair.source_column = a.attnum
          JOIN pg_attribute target ON target.attrelid = k.confrelid AND target.attnum = pair.target_column
          WHERE k.contype = 'f' AND k.conrelid = c.oid AND k.confrelid = 'contacts'::regclass
            AND target.attname = 'id'))
    ORDER BY 1, 2";

#[laravel::test]
async fn every_table_with_a_contact_reference_is_handled_by_the_merge(_app: Application) -> laravel::Result<()> {
    let schema: Vec<(String, String)> =
        db::transaction(async |tx| tx.query(SCHEMA_REFERENCES).select_as().await).await?;
    let handled: Vec<(String, String)> = CONTACT_REFERENCES
        .iter()
        .map(|(table, column, _)| ((*table).to_owned(), (*column).to_owned()))
        .collect();
    let forgotten: Vec<_> = schema.iter().filter(|reference| !handled.contains(reference)).collect();
    assert!(
        forgotten.is_empty(),
        "services::contact_merge must move, end or refuse these, and list them in CONTACT_REFERENCES: {forgotten:?}"
    );
    let gone: Vec<_> = handled.iter().filter(|reference| !schema.contains(reference)).collect();
    assert!(
        gone.is_empty(),
        "CONTACT_REFERENCES names columns that do not exist: {gone:?}"
    );
    Ok(())
}

async fn client(firm_id: i64, name: &str) -> laravel::Result<i64> {
    Ok(create!(Contact::factory() {
        firm_id: firm_id,
        contact_type: "client",
        name: name.to_owned(),
    })
    .await?
    .id)
}

async fn seed_sign_ins_and_mail(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    query!(
        "INSERT INTO portal_sessions (firm_id, contact_id, token_hash, expires_at, last_activity_at)
         VALUES ({firm_id}, {contact_id}, 'merge-session', now() + interval '1 hour', now())"
    )
    .insert()
    .await?;
    query!(
        "INSERT INTO portal_login_tokens
             (firm_id, contact_id, email_hash, magic_token_hash, otp_code_hash, expires_at)
         VALUES ({firm_id}, {contact_id}, 'e', 'merge-magic', 'merge-otp', now() + interval '1 hour')"
    )
    .insert()
    .await?;
    query!(
        "INSERT INTO mail_outbox
             (firm_id, contact_id, recipient_email_encrypted, subject_encrypted, body_encrypted, category, status)
         VALUES ({firm_id}, {contact_id}, 'e', 's', 'b', 'portal_invitation', 'sent')"
    )
    .insert()
    .await?;
    Ok(())
}

/// What a client of the portal leaves behind: a requested document, an access, a session, a sign-in code, an e-mail and
/// the log.
async fn seed_portal_client(firm_id: i64, contact_id: i64, admin: &User) -> laravel::Result<i64> {
    let legal_case = create!(LegalCase::factory() { firm_id: firm_id, contact_id: Some(contact_id) }).await?;
    let requirement = create!(DocumentRequirement {
        firm_id: firm_id,
        legal_case_id: legal_case.id,
        contact_id: contact_id,
        label_encrypted: "RG".to_string(),
        expected_kind: "rg_cnh".to_string(),
        status: "pendente".to_string(),
        manual_validation: false,
        created_by_id: Some(admin.id),
    })
    .await?;
    create!(PortalAccess {
        firm_id: firm_id,
        contact_id: contact_id,
        status: "ativo".to_owned(),
        legal_basis: "lgpd_7_v".to_owned(),
    })
    .await?;
    seed_sign_ins_and_mail(firm_id, contact_id).await?;
    portal::record_audit(
        firm_id,
        Some(contact_id),
        None,
        None,
        "portal.login.succeeded",
        None,
        None,
        json!({}),
    )
    .await?;
    Ok(requirement.id)
}

#[laravel::test]
async fn merging_a_portal_client_moves_requests_and_log_and_ends_sign_ins(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = member("admin").await?;
    let source = client(firm_id, "Cliente em dobro").await?;
    let target = client(firm_id, "Cliente que fica").await?;
    let requirement = seed_portal_client(firm_id, source, &admin).await?;

    Box::pin(async { merge(&app, &admin, source, target).await })
        .await
        .assert_redirect_to(format!("/erp/crm/contacts/{target}"));

    app.assert_database_missing("contacts", json!({ "id": source })).await;
    app.assert_database_has(
        "document_requirements",
        json!({ "id": requirement, "contact_id": target }),
    )
    .await;
    app.assert_database_has("portal_accesses", json!({ "contact_id": target, "status": "ativo" }))
        .await;
    app.assert_database_has(
        "portal_audit_logs",
        json!({ "contact_id": target, "action": "portal.login.succeeded" }),
    )
    .await;
    app.assert_database_missing("portal_sessions", json!({ "token_hash": "merge-session" }))
        .await;
    app.assert_database_missing("portal_login_tokens", json!({ "magic_token_hash": "merge-magic" }))
        .await;
    assert_nothing_points_at(source).await
}

async fn seed_waiting_mail(firm_id: i64, contact_id: i64, category: &str) -> laravel::Result<()> {
    query!(
        "INSERT INTO mail_outbox
             (firm_id, contact_id, recipient_email_encrypted, subject_encrypted, body_encrypted, category, status)
         VALUES ({firm_id}, {contact_id}, 'e', 's', 'b', {category}, 'pending')"
    )
    .insert()
    .await?;
    Ok(())
}

/// The e-mail that waits has the address of the contact that ends, so it stops. The request in it is unannounced again.
#[laravel::test]
async fn merging_stops_the_waiting_emails_of_the_contact_that_ends(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = member("admin").await?;
    let source = client(firm_id, "Cliente em dobro").await?;
    let target = client(firm_id, "Cliente que fica").await?;
    let requirement = seed_portal_client(firm_id, source, &admin).await?;
    query!(
        "UPDATE document_requirements SET portal_requested = true, portal_notified_at = now() WHERE id = {requirement}"
    )
    .update()
    .await?;
    seed_waiting_mail(firm_id, source, "portal_document_request").await?;
    seed_waiting_mail(firm_id, target, "portal_invitation").await?;

    Box::pin(async { merge(&app, &admin, source, target).await })
        .await
        .assert_redirect_to(format!("/erp/crm/contacts/{target}"));

    for (category, status) in [
        ("portal_document_request", "cancelled"),
        ("portal_invitation", "pending"),
        ("portal_invitation", "sent"),
    ] {
        app.assert_database_has(
            "mail_outbox",
            json!({ "contact_id": target, "category": category, "status": status }),
        )
        .await;
    }
    let moved = DocumentRequirement::find_or_fail(requirement).await?;
    assert_eq!(moved.contact_id, target);
    assert!(moved.portal_requested && moved.portal_notified_at.is_none());
    Ok(())
}

/// What was released to the contact that ends is not passed on: the firm decides again for the one that stays.
#[laravel::test]
async fn merging_ends_the_documents_released_to_the_contact_that_ends(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = member("admin").await?;
    let source = client(firm_id, "Cliente em dobro").await?;
    let target = client(firm_id, "Cliente que fica").await?;
    let requirement = seed_portal_client(firm_id, source, &admin).await?;
    seed_release(firm_id, source, requirement).await?;

    Box::pin(async { merge(&app, &admin, source, target).await })
        .await
        .assert_redirect_to(format!("/erp/crm/contacts/{target}"));
    app.assert_database_missing("portal_document_releases", json!({ "firm_id": firm_id }))
        .await;
    app.assert_database_has(
        "portal_audit_logs",
        json!({ "contact_id": target, "action": "portal.document.release_ended" }),
    )
    .await;
    Ok(())
}

/// A document of the case of `requirement`, released to `contact_id`.
async fn seed_release(firm_id: i64, contact_id: i64, requirement: i64) -> laravel::Result<()> {
    query!(
        "WITH document AS (
            INSERT INTO vault_documents (firm_id, legal_case_id, title_encrypted, kind, disk, storage_path,
                data_key_encrypted, mime_type, size_bytes, sha256)
            SELECT firm_id, legal_case_id, 't', 'other', 'vault', 'merge/release', 'k', 'application/pdf', 1,
                repeat('a', 64)
            FROM document_requirements WHERE id = {requirement} RETURNING *),
        version AS (
            INSERT INTO vault_document_versions (firm_id, document_id, version_number, disk, storage_path,
                data_key_encrypted, mime_type, size_bytes, sha256)
            SELECT firm_id, id, 1, disk, storage_path, data_key_encrypted, mime_type, size_bytes, sha256 FROM document
            RETURNING document_id)
        INSERT INTO portal_document_releases (firm_id, public_id, legal_case_id, contact_id, vault_document_id,
            version_number, name_encrypted, released_at)
        SELECT {firm_id}, repeat('b', 32), legal_case_id, {contact_id}, id, 1, 'n', now() FROM document, version"
    )
    .insert()
    .await?;
    Ok(())
}

/// No column of the list still holds the contact that went away.
async fn assert_nothing_points_at(contact_id: i64) -> laravel::Result<()> {
    for (table, column, _) in CONTACT_REFERENCES {
        let sql = format!("SELECT count(*) FROM {table} WHERE {column} = $1");
        let left =
            db::transaction(async |tx| tx.query(AssertSqlSafe(sql)).bind(contact_id).scalar::<i64>().await).await?;
        assert_eq!(left, Some(0), "{table}.{column}");
    }
    Ok(())
}
