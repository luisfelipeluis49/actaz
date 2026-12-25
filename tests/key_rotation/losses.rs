//! What keeps the command at exit code 1, and how the operator takes it off the list.

use app::config::filesystems::FILING_PROOFS_DISK;
use app::models::{Contact, Deadline, FirmUser, LegalCase};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;
use sha2::{Digest, Sha256};

use super::{app_with_previous_key, lost, member, previous};
use crate::common::members::{ADMIN_EMAIL, seeded_user};

async fn contact_with_lost_subject(firm_id: i64) -> laravel::Result<i64> {
    let contact = create!(Contact::factory() { firm_id: firm_id }).await?;
    let subject = lost()?;
    db::query!("UPDATE contacts SET subject = {subject} WHERE id = {contact.id}")
        .update()
        .await?;
    Ok(contact.id)
}

/// What the page of the security posture says about the last rotation.
async fn rotation_check(app: &Application) -> laravel::Result<(bool, String)> {
    let admin = seeded_user(ADMIN_EMAIL).await?;
    let page = app.get("/adm/seguranca/postura").acting_as(&admin).await;
    let page = page.assert_ok().assert_inertia();
    let checks = page
        .prop("checks")
        .and_then(|checks| checks.as_array())
        .expect("checks");
    let check = checks
        .iter()
        .find(|check| check["detail"].as_str().is_some_and(|text| text.contains("otação")))
        .expect("the check of the rotation");
    Ok((
        check["ok"].as_bool().expect("ok"),
        check["detail"].as_str().expect("detail").to_owned(),
    ))
}

#[laravel::test(app = app_with_previous_key)]
async fn a_rotation_with_values_left_out_is_recorded_as_incomplete(app: Application) -> laravel::Result<()> {
    let firm_id = member().await?.firm_id;
    let contact_id = contact_with_lost_subject(firm_id).await?;

    app.command("sealed:rotate-keys").await.assert_exit_code(1);
    let (ok, detail) = rotation_check(&app).await?;
    assert!(!ok && detail.contains("incompleta: 1 valor(es)"), "{detail}");

    app.command(&format!("sealed:rotate-keys --accept-lost contacts:{contact_id}"))
        .await
        .assert_exit_code(0);
    let (ok, detail) = rotation_check(&app).await?;
    assert!(ok && detail.contains("Última rotação"), "{detail}");
    Ok(())
}

#[laravel::test(app = app_with_previous_key)]
async fn an_accepted_loss_is_logged_and_counts_no_more(app: Application) -> laravel::Result<()> {
    let firm_id = member().await?.firm_id;
    let first = contact_with_lost_subject(firm_id).await?;
    let second = contact_with_lost_subject(firm_id).await?;

    let run = app
        .command(&format!("sealed:rotate-keys --accept-lost contacts:{first}"))
        .await;
    run.assert_exit_code(1);
    run.assert_output_contains(&format!("contacts: 1 ilegíveis, registros {second}"));
    app.assert_database_has(
        "activity_log",
        json!({ "action": "keys.loss_accepted", "subject_type": "contacts", "subject_id": first }),
    )
    .await;

    app.command(&format!("sealed:rotate-keys --accept-lost contacts:{second}"))
        .await
        .assert_exit_code(0);
    let again = app.command("sealed:rotate-keys").await;
    again.assert_exit_code(0);
    again.assert_output_contains("2 valores perdidos já foram aceitos");

    // One more value of the same record is a new loss.
    let description = lost()?;
    db::query!("UPDATE contacts SET description = {description} WHERE id = {first}")
        .update()
        .await?;
    app.command("sealed:rotate-keys").await.assert_exit_code(1);
    Ok(())
}

#[laravel::test(app = app_with_previous_key)]
async fn only_a_listed_record_can_be_accepted(app: Application) -> laravel::Result<()> {
    let contact_id = contact_with_lost_subject(member().await?.firm_id).await?;
    let unknown = [
        "contacts:0".to_owned(),
        "contacts".to_owned(),
        format!("legal_cases:{contact_id}"),
    ];
    for name in unknown {
        let run = app.command(&format!("sealed:rotate-keys --accept-lost {name}")).await;
        run.assert_exit_code(1);
        run.assert_error_output_contains("não listou esse registro");
    }
    app.assert_database_missing("activity_log", json!({ "action": "keys.loss_accepted" }))
        .await;
    Ok(())
}

/// A proof from before the Vault: its file is encrypted with `APP_KEY` itself.
async fn proof_outside_the_vault(member: &FirmUser) -> laravel::Result<i64> {
    let sha256 = hex::encode(Sha256::digest(b"x"));
    let firm_id = member.firm_id;
    let legal_case = create!(LegalCase::factory() { firm_id: firm_id }).await?;
    let deadline = create!(Deadline::factory() { firm_id: firm_id, legal_case_id: legal_case.id }).await?;
    let protocol = previous("2026.0001")?;
    let proof = db::query!(
        "INSERT INTO filing_proofs
             (firm_id, deadline_id, protocol_number, filed_at, disk, storage_path, size, mime, sha256, is_encrypted,
              created_at, updated_at)
         VALUES ({firm_id}, {deadline.id}, {protocol}, now(), {FILING_PROOFS_DISK}, 'x', 1, 'application/pdf',
             {sha256}, true, now(), now())
         RETURNING id"
    );
    Ok(proof.scalar::<i64>().await?.expect("proof"))
}

#[laravel::test(app = app_with_previous_key)]
async fn a_proof_file_outside_the_vault_still_needs_the_old_key(app: Application) -> laravel::Result<()> {
    let proof_id = proof_outside_the_vault(&member().await?).await?;

    let run = app.command("sealed:rotate-keys").await;

    run.assert_exit_code(1);
    run.assert_output_contains(&format!(
        "filing_proof_files: 1 arquivos ainda fora do Cofre, registros {proof_id}"
    ));
    run.assert_error_output_contains("vault:migrate-filing-proofs");
    db::query!("UPDATE filing_proofs SET erased_at = now() WHERE id = {proof_id}")
        .update()
        .await?;
    app.command("sealed:rotate-keys").await.assert_exit_code(0);
    Ok(())
}

#[laravel::test(app = app_with_previous_key)]
async fn a_proof_file_that_still_opens_cannot_be_given_up(app: Application) -> laravel::Result<()> {
    let disk = laravel::storage::fake(FILING_PROOFS_DISK)?;
    let proof_id = proof_outside_the_vault(&member().await?).await?;
    let command = format!("sealed:rotate-keys --accept-lost filing_proof_files:{proof_id}");
    disk.put("x", previous(&hex::encode("x"))?.into_bytes()).await?;

    let run = app.command(&command).await;
    run.assert_exit_code(1);
    run.assert_error_output_contains("o arquivo ainda abre");

    disk.put("x", lost()?.into_bytes()).await?;
    app.command(&command).await.assert_exit_code(0);
    app.command("sealed:rotate-keys").await.assert_exit_code(0);
    Ok(())
}
