use app::models::{Firm, FirmUser};
use app::services::court_filing::credentials;
use app::services::member_removal;
use app::services::retention::with_erasure;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;

use crate::common::members::{add_member, member, seeded_profile, seeded_user};

use super::{enroll_test_a1, enroll_test_cloud_a3, setup_fixture};

const SUPERVISIONADO_EMAIL: &str = "supervisionado@gammarogoncalves.com.br";

#[laravel::test]
async fn revoke_purges_ciphertext_enforces_cross_firm_404_and_appends_log(app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    let cred = enroll_test_a1(&firm, &fx.lawyer).await?;

    let other_member = seeded_user(SUPERVISIONADO_EMAIL).await?;
    app.post(format!("/erp/juridico/certificados/{}/revogar", cred.id))
        .acting_as(&other_member)
        .await
        .assert_status(403);

    let other_firm = create!(Firm::factory() {}).await?;
    let outsider = create!(app::models::User::factory() {}).await?;
    let admin_profile = seeded_profile("Administrator").await?;
    add_member(&other_firm, &outsider, admin_profile.id).await?;
    app.post(format!("/erp/juridico/certificados/{}/revogar", cred.id))
        .acting_as(&outsider)
        .await
        .assert_status(404);

    app.post(format!("/erp/juridico/certificados/{}/revogar", cred.id))
        .acting_as(&fx.lawyer)
        .await
        .assert_status(302);

    assert_credential_purged(cred.id).await?;
    let log_count = db::query!(
        "SELECT COUNT(*) FROM certificate_usage_logs
         WHERE firm_id = {firm.id} AND credential_id = {cred.id} AND action = 'revoked_purged'"
    )
    .scalar::<i64>()
    .await?;
    assert_eq!(log_count, Some(1));
    Ok(())
}

#[laravel::test]
async fn revoke_replay_is_rejected_with_409_and_preserves_audit_log(app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let cred = enroll_test_cloud_a3(fx.firm.id, &fx.lawyer).await?;

    app.post(format!("/erp/juridico/certificados/{}/revogar", cred.id))
        .acting_as(&fx.lawyer)
        .await
        .assert_status(302);

    app.post(format!("/erp/juridico/certificados/{}/revogar", cred.id))
        .acting_as(&fx.admin)
        .await
        .assert_status(409);

    let revoked_by = db::query!("SELECT revoked_by_user_id FROM filing_credentials WHERE id = {cred.id}")
        .scalar::<Option<i64>>()
        .await?
        .flatten();
    assert_eq!(revoked_by, Some(fx.lawyer.id));

    let log_count = db::query!(
        "SELECT COUNT(*) FROM certificate_usage_logs
         WHERE firm_id = {fx.firm.id} AND credential_id = {cred.id} AND action = 'revoked_purged'"
    )
    .scalar::<i64>()
    .await?;
    assert_eq!(log_count, Some(1));
    Ok(())
}

#[laravel::test]
async fn certificate_usage_logs_append_only_trigger_blocks_mutations(_app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let cred = enroll_test_cloud_a3(fx.firm.id, &fx.lawyer).await?;

    let update_err = db::query!("UPDATE certificate_usage_logs SET outcome = 'error' WHERE credential_id = {cred.id}")
        .update()
        .await;
    assert!(update_err.is_err(), "direct UPDATE on certificate_usage_logs must fail");

    let delete_err = db::query!("DELETE FROM certificate_usage_logs WHERE credential_id = {cred.id}")
        .delete()
        .await;
    assert!(delete_err.is_err(), "direct DELETE on certificate_usage_logs must fail");

    with_erasure(async || {
        db::query!(
            "UPDATE certificate_usage_logs SET user_id = NULL, actor_pseudonym = 'usuario_removido_test'
             WHERE credential_id = {cred.id}"
        )
        .update()
        .await
    })
    .await?;
    Ok(())
}

#[laravel::test]
async fn member_removal_purges_credentials_and_pseudonymizes_usage_logs(_app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(false).await?;
    let firm = credentials::set_firm_a1_custody(&fx.firm, &fx.admin, true, true).await?;
    let departing = create!(app::models::User::factory() {}).await?;
    let lawyer_profile = seeded_profile("AutonomousLawyer").await?;
    add_member(&firm, &departing, lawyer_profile.id).await?;
    let membership = FirmUser::find_or_fail(member(firm.id, departing.id).await?).await?;

    let a1 = enroll_test_a1(&firm, &departing).await?;
    let a3 = enroll_test_cloud_a3(firm.id, &departing).await?;

    let report = member_removal::remove(membership.user_id, &membership, &Default::default()).await?;
    assert!(!FirmUser::find_or_fail(membership.id).await?.active);
    assert_credential_purged(a1.id).await?;
    assert_credential_purged(a3.id).await?;

    let remaining_user_logs = db::query!(
        "SELECT COUNT(*) FROM certificate_usage_logs WHERE firm_id = {firm.id} AND user_id = {departing.id}"
    )
    .scalar::<i64>()
    .await?;
    assert_eq!(remaining_user_logs, Some(0));

    let pseudonymized_logs = db::query!(
        "SELECT COUNT(*) FROM certificate_usage_logs
         WHERE firm_id = {firm.id} AND actor_pseudonym = {report.pseudonym}"
    )
    .scalar::<i64>()
    .await?;
    assert_eq!(pseudonymized_logs, Some(2));
    Ok(())
}

type PurgedSecretRow = (String, Option<String>, Option<Vec<u8>>, Option<Vec<u8>>, Option<String>);

async fn assert_credential_purged(cred_id: i64) -> laravel::Result<()> {
    let (status, wrapped, pfx, pin, cloud): PurgedSecretRow = db::query!(
        "SELECT status, wrapped_dek, pfx_ciphertext, pin_ciphertext, cloud_credential_ref_encrypted
         FROM filing_credentials WHERE id = {cred_id}"
    )
    .select_as()
    .await?
    .into_iter()
    .next()
    .expect("cred row");
    assert_eq!(status, "revoked");
    assert!(wrapped.is_none() && pfx.is_none() && pin.is_none() && cloud.is_none());
    Ok(())
}
