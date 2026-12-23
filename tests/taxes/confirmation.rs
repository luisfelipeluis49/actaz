use super::{Fixture, date, fixture, issue_old_invoice, profile_update, set_regime};
use app::services::retention::with_erasure;
use app::services::taxes::calc::{self};
use app::services::taxes::{self, TaxComputation};
use laravel::db::query;
use laravel::testing::prelude::*;
use sha2::Digest;

#[laravel::test]
async fn conferir_stores_an_immutable_append_only_snapshot(_: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    set_regime(f.firm.id, "lucro_presumido", "competencia").await?;
    issue_old_invoice(&f, 1_000_000, "2026-10-01").await?;
    let month = date(2026, 10, 1);
    let live = taxes::compute(f.firm.id, month).await?;
    let revision = taxes::profile(f.firm.id).await?.revision;
    assert_unconfirmable_values_are_rejected(&f, revision, &live.digest()).await?;

    let id = taxes::confirm(f.firm.id, f.admin.id, month, revision, &live.digest()).await?;
    let rows = taxes::confirmations(f.firm.id, month).await?;
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].sequence, rows[0].net_due_cents), (1, 101_800));
    let (_, stored) = taxes::confirmation(f.firm.id, id).await?.expect("snapshot");
    assert_eq!(stored["net_due_cents"], "101800");
    assert_eq!(stored["rule_version"], calc::RULE_VERSION);

    // The same values cannot be conferido twice.
    assert!(
        taxes::confirm(f.firm.id, f.admin.id, month, revision, &live.digest())
            .await
            .is_err()
    );

    assert_snapshot_is_immutable(id).await;

    // New data makes the live values differ; a second conferência adds sequence 2 and keeps the first.
    issue_old_invoice(&f, 500_000, "2026-10-20").await?;
    let changed = taxes::compute(f.firm.id, month).await?;
    assert_ne!(changed.digest(), live.digest());
    taxes::confirm(f.firm.id, f.admin.id, month, revision, &changed.digest()).await?;
    let rows = taxes::confirmations(f.firm.id, month).await?;
    assert_eq!(rows.iter().map(|row| row.sequence).collect::<Vec<_>>(), vec![2, 1]);
    assert_eq!(
        rows[1].computed_sha256,
        live.digest(),
        "the first snapshot is untouched"
    );
    Ok(())
}

async fn assert_unconfirmable_values_are_rejected(f: &Fixture, revision: i64, digest: &str) -> laravel::Result<()> {
    // A stale profile revision and a digest the member never saw are both 409s.
    assert!(
        taxes::confirm(f.firm.id, f.admin.id, date(2026, 10, 1), revision + 1, digest)
            .await
            .is_err()
    );
    assert!(
        taxes::confirm(f.firm.id, f.admin.id, date(2026, 10, 1), revision, &"0".repeat(64))
            .await
            .is_err()
    );
    // The month in progress cannot be conferido.
    let current = taxes::current_month()?;
    assert!(
        taxes::confirm(f.firm.id, f.admin.id, current, revision, digest)
            .await
            .is_err()
    );
    Ok(())
}

async fn assert_snapshot_is_immutable(id: i64) {
    // The database refuses to change or remove a snapshot, even with raw SQL.
    assert!(
        query!("UPDATE tax_period_confirmations SET net_due_cents = 0 WHERE id = {id}")
            .update()
            .await
            .is_err()
    );
    assert!(
        query!("UPDATE tax_period_confirmations SET computed = '{{}}'::jsonb WHERE id = {id}")
            .update()
            .await
            .is_err()
    );
    assert!(
        query!("DELETE FROM tax_period_confirmations WHERE id = {id}")
            .delete()
            .await
            .is_err()
    );
    assert!(query!("TRUNCATE tax_period_confirmations").statement().await.is_err());
}

#[laravel::test]
async fn member_removal_keeps_the_snapshots_and_drops_the_user_id(_: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    set_regime(f.firm.id, "lucro_presumido", "competencia").await?;
    issue_old_invoice(&f, 1_000_000, "2026-10-01").await?;
    let month = date(2026, 10, 1);
    let live = taxes::compute(f.firm.id, month).await?;
    let revision = taxes::profile(f.firm.id).await?.revision;
    let id = taxes::confirm(f.firm.id, f.admin.id, month, revision, &live.digest()).await?;
    let mut update = profile_update(&taxes::profile(f.firm.id).await?);
    update.iss_rate_bps = 200;
    taxes::save_profile(f.firm.id, f.admin.id, revision, &update).await?;

    with_erasure(async || {
        taxes::pseudonymize_member_in(f.firm.id, f.admin.id, "membro-removido").await?;
        Ok(())
    })
    .await?;

    let row = query!("SELECT confirmed_by_user_id, confirmed_by_pseudonym, net_due_cents FROM tax_period_confirmations WHERE id = {id}")
        .select_one_as::<(Option<i64>, Option<String>, i64)>()
        .await?
        .expect("snapshot survives");
    assert_eq!(row, (None, Some("membro-removido".to_owned()), 101_800));
    assert_profile_editor_is_erased(&f).await?;
    assert_eq!(
        taxes::confirmations(f.firm.id, month).await?[0].confirmed_by.as_deref(),
        Some("membro-removido")
    );
    // Nothing but the actor may change, even now.
    assert!(
        query!("UPDATE tax_period_confirmations SET net_due_cents = 1 WHERE id = {id}")
            .update()
            .await
            .is_err()
    );
    Ok(())
}

async fn assert_profile_editor_is_erased(f: &Fixture) -> laravel::Result<()> {
    let editor = query!("SELECT updated_by_user_id FROM firm_tax_profiles WHERE firm_id = {f.firm.id}")
        .scalar::<Option<i64>>()
        .await?
        .flatten();
    assert_eq!(editor, None);
    Ok(())
}

/// A month confirmed before the CSLL had its own credit must not look changed.
#[test]
fn an_old_snapshot_keeps_its_digest() {
    let old = r#"{"rule_version":"2026-12-09.1","period":"2026-10","regime":"lucro_presumido","basis":"competencia","profile_revision":1,"gross_revenue_cents":"1000000","rbt12":null,"simples":null,"lines":[],"credits":{"irrf_cents":"15000","csrf_cents":"46500","iss_cents":"0"},"estimated_cents":"0","credits_applied_cents":"0","net_due_cents":"0","excess_credit_cents":"0","warnings":[]}"#;
    let snapshot: TaxComputation = serde_json::from_str(old).expect("old snapshot");
    assert_eq!(snapshot.credits.csll_cents, 0);
    assert_eq!(snapshot.digest(), hex::encode(sha2::Sha256::digest(old)));
}
