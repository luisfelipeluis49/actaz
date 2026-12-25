//! Confidential cases and documents: who may take them over, and what that opens (ADR 0019).

use app::models::{ActivityLog, CaseMember, LEVEL_CONFIDENCIAL, LegalCase, User};
use app::services::vault::{self, NewDocument};
use laravel::db;
use laravel::testing::prelude::*;

use super::{World, world};
use crate::common::members::member_with_permissions;

/// Manages cases, and sees a confidential one only when it is their own.
async fn successor(w: &World) -> laravel::Result<User> {
    let successor = member_with_permissions(&w.firm, &["law.cases.view", "law.cases.manage"]).await?;
    db::query!("UPDATE legal_cases SET confidentiality_level = {LEVEL_CONFIDENCIAL} WHERE id = {w.legal_case.id}")
        .update()
        .await?;
    assert!(!sees_the_case(w, &successor).await?);
    Ok(successor)
}

async fn sees_the_case(w: &World, user: &User) -> laravel::Result<bool> {
    LegalCase::can_view_id(user.id, w.firm.id, Some(w.legal_case.id)).await
}

/// Being responsible means seeing the case, and its history says how the person came to see it.
#[laravel::test]
async fn whoever_takes_a_confidential_case_sees_it_and_the_history_says_so(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let successor = successor(&w).await?;
    w.remove(&app, &w.admin, &w.all_to(&successor))
        .await
        .assert_redirect_to("/adm/users");

    assert!(sees_the_case(&w, &successor).await?);
    let logged = ActivityLog::query()
        .filter(ActivityLog::action.eq("legal_case.responsible_changed") & ActivityLog::subject_id.eq(w.legal_case.id))
        .first_or_fail()
        .await?;
    assert_eq!(logged.metadata["gives_access"], json!(true));
    assert_eq!(logged.metadata["to"], json!(successor.id));
    Ok(())
}

/// "Sem responsável" is no answer for a confidential case that only the leaver could see.
#[laravel::test]
async fn a_confidential_case_keeps_a_person(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let colleague = successor(&w).await?;
    let mut answers = w.all_to(&w.admin);
    answers[0].1 = "ninguem".to_owned();
    w.remove(&app, &w.admin, &answers).await.assert_invalid(&["cases"]);
    assert!(w.still_a_member().await?);

    CaseMember::add(w.firm.id, w.legal_case.id, colleague.id, Some(w.admin.id)).await?;
    w.remove(&app, &w.admin, &answers)
        .await
        .assert_redirect_to("/adm/users");
    let left = LegalCase::find_or_fail(w.legal_case.id).await?;
    assert_eq!(left.responsible_user_id, None);
    Ok(())
}

/// Without the case itself, its deadline and its tasks are no way in.
#[laravel::test]
async fn a_deadline_alone_does_not_open_a_confidential_case(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let successor = successor(&w).await?;
    let mut answers = w.all_to(&successor);
    answers[0].1 = w.admin.id.to_string();
    w.remove(&app, &w.admin, &answers).await.assert_invalid(&["deadlines"]);

    // An emergency access ends after some hours; then the deadline would be with somebody who cannot open it.
    db::query!(
        "INSERT INTO break_glass_requests (firm_id, legal_case_id, requester_user_id, justification_encrypted, status,
             expires_at)
         VALUES ({w.firm.id}, {w.legal_case.id}, {successor.id}, 'x', 'approved', now() + INTERVAL '2 hours')"
    )
    .statement()
    .await?;
    assert!(sees_the_case(&w, &successor).await?);
    w.remove(&app, &w.admin, &answers).await.assert_invalid(&["deadlines"]);
    assert!(w.still_a_member().await?);
    Ok(())
}

/// An obligation of the leaver about a confidential document without a case.
async fn obligation_on_a_document(w: &World) -> laravel::Result<i64> {
    let document = NewDocument {
        title: "Contrato reservado",
        kind: "other",
        legal_case_id: None,
        contact_id: None,
        uploaded_by_id: None,
        retention_obligation: false,
        source_filing_proof_id: None,
        record_upload: false,
    };
    let pdf = b"%PDF-1.4\n1 0 obj\n<<>>\nendobj\ntrailer\n<<>>\n%%EOF".to_vec();
    let document_id = Box::pin(vault::store_bytes(w.firm.id, document, pdf)).await?.id;
    db::query!("UPDATE vault_documents SET confidentiality_level = {LEVEL_CONFIDENCIAL} WHERE id = {document_id}")
        .update()
        .await?;
    let title = laravel::crypt::encrypt_string("Renovar o contrato")?;
    let id = db::query!(
        "INSERT INTO document_obligations (firm_id, kind, title_encrypted, vault_document_id, due_on, series_start_on,
             responsible_user_id)
         VALUES ({w.firm.id}, 'renovacao_contrato', {title}, {document_id}, '2028-02-10', '2028-02-10', {w.leaver.id})
         RETURNING id"
    )
    .scalar::<i64>()
    .await?;
    Ok(id.expect("an obligation"))
}

async fn person_of_obligation(id: i64) -> laravel::Result<Option<i64>> {
    let person = db::query!("SELECT responsible_user_id FROM document_obligations WHERE id = {id}")
        .scalar::<Option<i64>>()
        .await?;
    Ok(person.flatten())
}

#[laravel::test]
async fn an_obligation_goes_to_nobody_who_may_not_see_its_document(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let id = obligation_on_a_document(&w).await?;
    let clerk = member_with_permissions(&w.firm, &["law.cases.view", "law.cases.manage"]).await?;
    w.open_work(&app, &w.admin)
        .await
        .assert_json_path("counts.obligations", 1);
    let mut answers = w.all_to(&clerk);
    answers.push(("obligations", clerk.id.to_string()));
    w.remove(&app, &w.admin, &answers)
        .await
        .assert_invalid(&["obligations"]);

    answers[3].1 = w.admin.id.to_string();
    w.remove(&app, &w.admin, &answers)
        .await
        .assert_redirect_to("/adm/users");
    assert_eq!(person_of_obligation(id).await?, Some(w.admin.id));
    Ok(())
}

/// The number would tell a manager of a document that they may not see. The work still finds a person.
#[laravel::test]
async fn an_obligation_on_a_hidden_document_is_not_counted(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let id = obligation_on_a_document(&w).await?;
    let manager = member_with_permissions(&w.firm, &["equipe.gerir", "law.cases.view", "law.cases.manage"]).await?;
    let seen = w.open_work(&app, &manager).await;
    assert!(seen.json()["counts"].get("obligations").is_none(), "{}", seen.text());
    w.remove(&app, &manager, &w.all_to(&w.lawyer))
        .await
        .assert_redirect_to("/adm/users");
    let keeper = person_of_obligation(id).await?.expect("somebody who may see it");
    assert_ne!(keeper, manager.id);
    assert_ne!(keeper, w.leaver.id);
    Ok(())
}
