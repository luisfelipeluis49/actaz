use std::sync::Arc;

use app::models::case_act_explanation::CaseActExplanation;
use app::models::{Firm, FirmUser, Profile, User, WhatsappThread};
use app::services::agent_runtime::RuntimeLlmOverride;
use app::services::agents::LlmProvider;
use app::services::whatsapp::{FakeWhatsappClient, WhatsappClient, WhatsappClientOverride};
use laravel::crypt;
use laravel::db::query;
use laravel::model::create;
use laravel::testing::{TestResponse, prelude::*};
use laravel::time::Span;

use crate::common::pii_support::{Capture, completion};

use super::{app_with_gemini, login_portal_client, run_generate_for_publication, seed_open_case_with_publication};

async fn portal_explanations(app: &Application, login_res: &TestResponse, case_id: i64) -> Vec<serde_json::Value> {
    let res = app
        .get(format!("/portal/processos/{case_id}"))
        .with_cookies_from(login_res)
        .header("X-Inertia", "true")
        .await;
    res.assert_ok();
    res.json()["props"]["act_explanations"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

#[laravel::test(app = app_with_gemini)]
async fn approval_publishes_to_portal_logs_activity_and_enforces_revision_and_tenancy(
    app: Application,
) -> laravel::Result<()> {
    let fix = seed_open_case_with_publication("Despacho de 20/12/2026.").await?;
    let capture = Arc::new(Capture::scripted([completion("Em 20/12/2026 houve despacho.")]));
    app.swap(RuntimeLlmOverride(Some(capture as Arc<dyn LlmProvider>)));

    let draft = generate_via_http(&app, &fix).await?;
    let portal_login = login_portal_client(&app, &fix).await?;
    assert!(
        portal_explanations(&app, &portal_login, fix.legal_case.id)
            .await
            .is_empty()
    );

    let url = format!(
        "/erp/juridico/cases/{}/explicacoes/{}/aprovar",
        fix.legal_case.id, draft.id
    );
    app.post(&url)
        .acting_as(&fix.admin)
        .json(
            json!({ "approved_text": "Revisado.", "publish_to_portal": true, "send_whatsapp": false, "revision": 999 }),
        )
        .await
        .assert_status(409);

    app.post(&url)
        .acting_as(&fix.admin)
        .json(json!({ "approved_text": "Explicação aprovada para o cliente.", "publish_to_portal": true, "send_whatsapp": false, "revision": draft.revision }))
        .await
        .assert_redirect_to(format!("/erp/juridico/cases/{}", fix.legal_case.id));

    assert_approved_on_portal_and_isolated(&app, &portal_login, &fix, draft.id, draft.revision).await
}

async fn generate_via_http(app: &Application, fix: &super::CaseFixture) -> laravel::Result<CaseActExplanation> {
    app.post(format!("/erp/juridico/cases/{}/explicacoes", fix.legal_case.id))
        .acting_as(&fix.admin)
        .json(json!({ "source_kind": "publication", "source_id": fix.publication.id, "act_kind": "despacho" }))
        .await
        .assert_redirect_to(format!("/erp/juridico/cases/{}", fix.legal_case.id));
    Ok(CaseActExplanation::query()
        .filter(CaseActExplanation::legal_case_id.eq(fix.legal_case.id))
        .first()
        .await?
        .expect("draft row"))
}

async fn assert_approved_on_portal_and_isolated(
    app: &Application,
    portal_login: &TestResponse,
    fix: &super::CaseFixture,
    draft_id: i64,
    prev_revision: i64,
) -> laravel::Result<()> {
    let (firm_id, case_id) = (fix.firm.id, fix.legal_case.id);
    app.assert_database_has(
        "activity_log",
        json!({ "firm_id": firm_id, "action": "case_act_explanation.approved", "subject_id": draft_id }),
    )
    .await;
    let items = portal_explanations(app, portal_login, case_id).await;
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["explanation"], "Explicação aprovada para o cliente.");

    let other_user = seed_other_firm_admin().await?;
    app.post(format!("/erp/juridico/cases/{case_id}/explicacoes/{draft_id}/aprovar"))
        .acting_as(&other_user)
        .json(json!({ "approved_text": "Hack", "publish_to_portal": true, "send_whatsapp": false, "revision": prev_revision + 1 }))
        .await
        .assert_status(404);
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn reject_blocks_terminal_replay_with_409(app: Application) -> laravel::Result<()> {
    let fix = seed_open_case_with_publication("Despacho de 20/12/2026.").await?;
    let capture = Arc::new(Capture::scripted([completion("Em 20/12/2026 houve despacho.")]));
    let draft = run_generate_for_publication(&fix, capture as Arc<dyn LlmProvider>, false)
        .await?
        .expect("draft");

    app.post(format!(
        "/erp/juridico/cases/{}/explicacoes/{}/rejeitar",
        fix.legal_case.id, draft.id
    ))
    .acting_as(&fix.admin)
    .json(json!({ "revision": draft.revision }))
    .await
    .assert_redirect_to(format!("/erp/juridico/cases/{}", fix.legal_case.id));

    app.post(format!("/erp/juridico/cases/{}/explicacoes/{}/aprovar", fix.legal_case.id, draft.id))
        .acting_as(&fix.admin)
        .json(json!({ "approved_text": "Tentar reabrir", "publish_to_portal": false, "send_whatsapp": false, "revision": draft.revision + 1 }))
        .await
        .assert_status(409);
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn whatsapp_outside_24h_uses_neutral_atualizacao_portal_template_and_requires_opt_in(
    app: Application,
) -> laravel::Result<()> {
    let fix = seed_open_case_with_publication("Despacho de 20/12/2026.").await?;
    let draft = seed_simple_draft(&fix).await?;
    let fake_wa = Arc::new(FakeWhatsappClient::new("verify-220"));
    app.swap(WhatsappClientOverride(Some(
        Arc::clone(&fake_wa) as Arc<dyn WhatsappClient>
    )));

    let thread = seed_expired_whatsapp_thread(fix.firm.id, fix.contact.id).await?;
    let url = format!(
        "/erp/juridico/cases/{}/explicacoes/{}/aprovar",
        fix.legal_case.id, draft.id
    );
    let body = json!({ "approved_text": "Texto confidencial.", "publish_to_portal": true, "send_whatsapp": true, "revision": draft.revision });

    app.post(&url)
        .acting_as(&fix.admin)
        .json(&body)
        .await
        .assert_status(422);

    let now = laravel::now().timestamp();
    query!("UPDATE whatsapp_threads SET opted_in_at = {now} WHERE id = {thread.id}")
        .update()
        .await?;
    app.post(&url)
        .acting_as(&fix.admin)
        .json(&body)
        .await
        .assert_redirect_to(format!("/erp/juridico/cases/{}", fix.legal_case.id));

    assert_sent_utility_template(&fake_wa, draft.id).await
}

async fn seed_simple_draft(fix: &super::CaseFixture) -> laravel::Result<CaseActExplanation> {
    let capture = Arc::new(Capture::scripted([completion("Em 20/12/2026 houve despacho.")]));
    Ok(
        run_generate_for_publication(fix, capture as Arc<dyn LlmProvider>, false)
            .await?
            .expect("draft"),
    )
}

async fn assert_sent_utility_template(fake_wa: &FakeWhatsappClient, explanation_id: i64) -> laravel::Result<()> {
    let updated = CaseActExplanation::find_or_fail(explanation_id).await?;
    assert_eq!(updated.status, "sent");
    assert_eq!(updated.whatsapp_channel_mode.as_deref(), Some("utility_template"));
    assert!(fake_wa.sent.lock().unwrap().is_empty());
    let templates = fake_wa.sent_templates.lock().unwrap();
    assert_eq!(templates.len(), 1);
    assert_eq!(templates[0].template_name, "atualizacao_portal");
    assert_eq!(templates[0].body_params, vec!["andamento processual".to_string()]);
    Ok(())
}

async fn seed_expired_whatsapp_thread(firm_id: i64, contact_id: i64) -> laravel::Result<WhatsappThread> {
    let expired = laravel::now().timestamp().checked_sub(Span::new().hours(2)).unwrap();
    create!(WhatsappThread {
        firm_id: firm_id,
        contact_id: Some(contact_id),
        phone_hash: "wa-hash-220".to_string(),
        phone_encrypted: "5511999990001".to_string(),
        window_expires_at: Some(expired),
        opted_in_at: None,
        opted_out_at: None,
    })
    .await
}

async fn seed_other_firm_admin() -> laravel::Result<User> {
    let firm = create!(Firm::factory() {}).await?;
    let user = create!(User::factory() {}).await?;
    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first()
        .await?
        .expect("admin profile");
    let _ = crypt::encrypt_string("ok")?;
    create!(FirmUser {
        firm_id: firm.id,
        user_id: user.id,
        profile_id: admin_profile.id,
        active: true,
        status: "ativo".to_string(),
    })
    .await?;
    Ok(user)
}
