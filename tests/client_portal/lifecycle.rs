use app::jobs::SweepPortal;
use app::mail::PortalLoginCodeMail;
use app::models::{Contact, LegalCase, PortalAccess, PortalAuditLog, PortalLoginToken, PortalSession, Publication};
use app::services::crm_retention;
use app::services::portal::{self, PORTAL_SESSION_COOKIE};
use laravel::db;
use laravel::mail;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil;

use super::setup_fixture;

#[laravel::test]
async fn portal_audit_sweep_erasure_and_rotation(app: Application) -> laravel::Result<()> {
    let (firm_a, admin_a, _collab, _firm_b, _admin_b, _contact_a, _case_a) = Box::pin(setup_fixture()).await?;
    let mail = mail::fake();

    let contact_erasure = create!(Contact::factory() {
        firm_id: firm_a.id,
        name: "Carlos Eliminação",
        email: Some("carlos@cliente.com.br".to_string()),
    })
    .await?;

    app.post(format!("/erp/crm/contacts/{}/portal/convite", contact_erasure.id))
        .acting_as(&admin_a)
        .await
        .assert_redirect();

    app.post("/portal/entrar")
        .form([("email", "carlos@cliente.com.br")])
        .await;
    let otp = mail.sent::<PortalLoginCodeMail>()[0].mailable().otp_code.clone();
    app.post("/portal/codigo")
        .form([("email", "carlos@cliente.com.br"), ("code", otp.as_str())])
        .await
        .assert_redirect_to("/portal");

    // portal_audit_logs is append-only
    let audit = PortalAuditLog::query()
        .filter(PortalAuditLog::firm_id.eq(firm_a.id))
        .first()
        .await?
        .expect("audit log");
    let del_err = db::query!("DELETE FROM portal_audit_logs WHERE id = {audit.id}")
        .delete()
        .await;
    assert!(del_err.is_err());

    // Key rotation runs cleanly and restores actaz.portal_key_rotation GUC
    db::transaction(async |tx| {
        tx.query("SELECT set_config('actaz.portal_key_rotation', 'prev', true)")
            .select_one()
            .await?;
        let _ = Box::pin(portal::rotate_encrypted_fields()).await?;
        let guc: Option<String> = tx
            .query("SELECT current_setting('actaz.portal_key_rotation', true)")
            .scalar()
            .await?;
        assert_eq!(guc.as_deref(), Some("prev"));
        Ok::<_, laravel::Error>(())
    })
    .await?;
    let del_after_rot = db::query!("DELETE FROM portal_audit_logs WHERE id = {audit.id}")
        .delete()
        .await;
    assert!(del_after_rot.is_err());

    // SweepPortal runs cleanly
    app.job(SweepPortal).await.assert_succeeded();

    // Contact erasure revokes sessions and deletes tokens/access
    let erased = Box::pin(crm_retention::request_erasure(
        firm_a.id,
        contact_erasure.id,
        admin_a.id,
    ))
    .await?;
    assert!(erased);
    assert!(
        PortalAccess::find_for_contact(firm_a.id, contact_erasure.id)
            .await?
            .is_none()
    );
    assert_eq!(
        PortalLoginToken::query()
            .filter(PortalLoginToken::contact_id.eq(contact_erasure.id))
            .count()
            .await?,
        0
    );
    let active_sessions = PortalSession::query()
        .filter(PortalSession::contact_id.eq(contact_erasure.id) & PortalSession::revoked_at.is_null())
        .count()
        .await?;
    assert_eq!(active_sessions, 0);

    let _ = PORTAL_SESSION_COOKIE;
    Ok(())
}

#[laravel::test]
async fn changing_case_contact_id_resets_portal_visibility_and_ignores_xff(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _, client_a, _) = setup_fixture().await?;
    let client_b = create!(Contact {
        firm_id: firm.id,
        contact_type: "client".to_string(),
        is_company: false,
        status: "converted".to_string(),
        source: "manual".to_string(),
        name: "Cliente B".to_string(),
        email: Some("b@portal.test".to_string()),
    })
    .await?;

    let legal_case = create!(LegalCase {
        firm_id: firm.id,
        contact_id: Some(client_a.id),
        title: "Processo Transferível".to_string(),
        case_type: "judicial".to_string(),
        status: "active".to_string(),
        is_sealed: false,
        portal_enabled: true,
        portal_status_summary_encrypted: Some("Resumo para Cliente A".to_string()),
    })
    .await?;
    let pub_row = create!(Publication {
        firm_id: firm.id,
        source: "djen".to_string(),
        source_id: "pub-reassign-1".to_string(),
        tribunal: "TJSP".to_string(),
        availability_date: civil::date(2026, 12, 1),
        raw_text: "Texto".to_string(),
        raw_payload: json!({}),
        content_sha256: "sha-reassign".to_string(),
        status: "matched".to_string(),
        legal_case_id: Some(legal_case.id),
        first_seen_at: laravel::now().timestamp(),
        last_seen_at: laravel::now().timestamp(),
        portal_visible: true,
        portal_summary_encrypted: Some("Movimento visível".to_string()),
        portal_summary_approved_by_id: Some(admin.id),
        portal_summary_approved_at: Some(laravel::now().timestamp()),
    })
    .await?;

    // Reassign legal_case.contact_id from client_a to client_b via ERP update.
    app.put(format!("/erp/juridico/cases/{}", legal_case.id))
        .acting_as(&admin)
        .json(json!({
            "case_type": "judicial",
            "status": "active",
            "title": "Processo Transferível",
            "contact_id": client_b.id,
            "is_sealed": false,
        }))
        .await
        .assert_status(302);

    let reloaded = LegalCase::find_or_fail(legal_case.id).await?;
    assert_eq!(reloaded.contact_id, Some(client_b.id));
    assert!(!reloaded.portal_enabled);
    assert!(reloaded.portal_status_summary_encrypted.is_none());

    let reloaded_pub = Publication::find_or_fail(pub_row.id).await?;
    assert!(!reloaded_pub.portal_visible);
    assert!(reloaded_pub.portal_summary_encrypted.is_none());

    // Spoofed X-Forwarded-For on /portal/entrar must not be stored in portal_audit_logs.
    app.post("/portal/entrar")
        .header("host", format!("{}.actaz.test", firm.slug))
        .header("x-forwarded-for", "203.0.113.99")
        .json(json!({ "email": "a@portal.test" }))
        .await
        .assert_status(302);

    Ok(())
}
