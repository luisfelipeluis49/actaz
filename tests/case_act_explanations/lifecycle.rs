use std::sync::Arc;

use app::models::case_act_explanation::CaseActExplanation;
use app::models::{Contact, FirmUser, Profile, User};
use app::services::agents::LlmProvider;
use app::services::case_act_explanations::{
    ApproveExplanationInput, approve_explanation, export_for_contact, merge_contact_in, pseudonymize_member_in,
    rotate_encrypted_fields, scrub_for_contact, scrub_for_contact_in,
};
use laravel::db::{self, query};
use laravel::model::create;
use laravel::testing::prelude::*;

use crate::common::pii_support::{Capture, completion};

use super::{CaseFixture, app_with_gemini, run_generate_for_publication, seed_open_case_with_publication};

async fn create_approved_explanation(fix: &CaseFixture, text: &str) -> laravel::Result<CaseActExplanation> {
    let capture = Arc::new(Capture::scripted([completion("Em 20/12/2026 houve despacho.")]));
    let draft = run_generate_for_publication(fix, capture as Arc<dyn LlmProvider>, false)
        .await?
        .expect("draft");
    approve_explanation(
        ApproveExplanationInput {
            firm_id: fix.firm.id,
            case_id: fix.legal_case.id,
            explanation_id: draft.id,
            actor_user_id: fix.admin.id,
            approved_text: text,
            publish_to_portal: true,
            send_whatsapp: false,
            expected_revision: draft.revision,
        },
        None,
    )
    .await
}

#[laravel::test(app = app_with_gemini)]
async fn lgpd_export_and_member_removal_cover_explanations(_app: Application) -> laravel::Result<()> {
    let fix = seed_open_case_with_publication("Despacho de 20/12/2026.").await?;
    let approved = create_approved_explanation(&fix, "Explicação aprovada para exportação LGPD.").await?;

    let exported = export_for_contact(fix.firm.id, fix.contact.id).await?;
    assert_eq!(exported.len(), 1);
    assert_eq!(exported[0].explanation, "Explicação aprovada para exportação LGPD.");

    let extra_user = create!(User::factory() {}).await?;
    let profile = Profile::query()
        .filter(Profile::name.eq("AutonomousLawyer"))
        .first()
        .await?
        .expect("profile");
    let _membership = create!(FirmUser {
        firm_id: fix.firm.id,
        user_id: extra_user.id,
        profile_id: profile.id,
        active: true,
        status: "ativo".to_string(),
    })
    .await?;
    query!(
        "UPDATE case_act_explanations SET generated_by_user_id = {extra_user.id}, approved_by_user_id = {extra_user.id} WHERE id = {approved.id}"
    )
    .update()
    .await?;
    pseudonymize_member_in(fix.firm.id, extra_user.id).await?;
    let after = CaseActExplanation::find_or_fail(approved.id).await?;
    assert!(after.generated_by_user_id.is_none());
    assert!(after.approved_by_user_id.is_none());
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn contact_merge_and_erasure_cover_explanations(_app: Application) -> laravel::Result<()> {
    let fix = seed_open_case_with_publication("Despacho de 20/12/2026.").await?;
    let approved = create_approved_explanation(&fix, "Explicação para merge e eliminação.").await?;

    let target = create!(Contact {
        firm_id: fix.firm.id,
        contact_type: "client".to_string(),
        is_company: false,
        status: "active".to_string(),
        source: "manual".to_string(),
        name: "Maria Destino".to_string(),
        email: Some("maria.destino@example.test".to_string()),
    })
    .await?;
    db::transaction(async |tx| merge_contact_in(tx, fix.firm.id, fix.contact.id, target.id).await).await?;
    assert_eq!(
        CaseActExplanation::find_or_fail(approved.id).await?.contact_id,
        Some(target.id)
    );

    scrub_for_contact(fix.firm.id, target.id).await?;
    assert!(CaseActExplanation::find(approved.id).await?.is_none());
    Ok(())
}

const PREVIOUS_KEY: &str = "test-only-old-key-for-explan-220";

fn app_with_previous_key() -> Application {
    app::testing::configure()
        .with_env("GEMINI_API_KEY", "synthetic-test-key")
        .with_env("GEMINI_PAID_SERVICES", "true")
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", PREVIOUS_KEY)
        .create()
}

#[laravel::test(app = app_with_previous_key)]
async fn rotate_encrypted_fields_rewraps_all_three_columns_from_previous_key(_app: Application) -> laravel::Result<()> {
    let fix = seed_open_case_with_publication("Despacho de 20/12/2026.").await?;
    let approved = create_approved_explanation(&fix, "Texto aprovado para rotação.").await?;
    let old = laravel::crypt::Encrypter::new(PREVIOUS_KEY, laravel::crypt::Cipher::Aes256Cbc)?;
    let old_facts = old.encrypt_string("{\"act_kind\":\"despacho\"}")?;
    let old_draft = old.encrypt_string("Rascunho antigo")?;
    let old_approved = old.encrypt_string("Aprovado antigo")?;
    query!(
        "UPDATE case_act_explanations
         SET structured_facts_json_encrypted = {old_facts},
             draft_text_encrypted = {old_draft},
             approved_text_encrypted = {old_approved}
         WHERE id = {approved.id}"
    )
    .update()
    .await?;

    let rotated = rotate_encrypted_fields().await?;
    assert!(rotated >= 1, "expected at least 1 rotated row, got {rotated}");
    let after = CaseActExplanation::find_or_fail(approved.id).await?;
    assert!(!after.structured_facts_json_encrypted.uses_previous_key());
    assert!(!after.draft_text_encrypted.uses_previous_key());
    assert!(!after.approved_text_encrypted.as_ref().unwrap().uses_previous_key());
    assert_eq!(
        after.structured_facts_json_encrypted.as_str(),
        "{\"act_kind\":\"despacho\"}"
    );
    assert_eq!(after.draft_text_encrypted.as_str(), "Rascunho antigo");
    assert_eq!(
        after.approved_text_encrypted.as_ref().unwrap().as_str(),
        "Aprovado antigo"
    );
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn scrub_for_contact_in_resets_guard_tokens_and_clears_publication_summary(
    _app: Application,
) -> laravel::Result<()> {
    let fix = seed_open_case_with_publication("Despacho de 20/12/2026.").await?;
    let approved = create_approved_explanation(&fix, "Explicação aprovada para anonimização.").await?;
    let rejected_tokens = json!(["R$ 50.000,00"]);
    query!("UPDATE case_act_explanations SET guard_rejected_tokens_json = {rejected_tokens} WHERE id = {approved.id}")
        .update()
        .await?;

    db::transaction(async |tx| scrub_for_contact_in(tx, fix.firm.id, fix.contact.id).await).await?;

    let after = CaseActExplanation::find_or_fail(approved.id).await?;
    assert!(after.contact_id.is_none());
    assert!(!after.portal_visible);
    assert!(after.guard_rejected_tokens().is_empty());
    assert_eq!(after.draft_text_encrypted.as_str(), "[removido]");
    let pub_row = app::models::Publication::find_or_fail(fix.publication.id).await?;
    assert!(!pub_row.portal_visible);
    assert!(pub_row.portal_summary_encrypted.is_none());
    Ok(())
}
