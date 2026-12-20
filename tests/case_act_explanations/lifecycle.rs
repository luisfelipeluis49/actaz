use std::sync::Arc;

use app::models::case_act_explanation::CaseActExplanation;
use app::models::{Contact, FirmUser, Profile, User};
use app::services::agents::LlmProvider;
use app::services::case_act_explanations::{
    ApproveExplanationInput, approve_explanation, export_for_contact, merge_contact_in, pseudonymize_member_in,
    rotate_encrypted_fields, scrub_for_contact,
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

#[laravel::test(app = app_with_gemini)]
async fn rotate_encrypted_fields_handles_case_act_explanations_cleanly(_app: Application) -> laravel::Result<()> {
    let fix = seed_open_case_with_publication("Despacho de 20/12/2026.").await?;
    let _approved = create_approved_explanation(&fix, "Texto aprovado para rotação.").await?;
    let rotated = rotate_encrypted_fields().await?;
    assert_eq!(rotated, 0);
    Ok(())
}
