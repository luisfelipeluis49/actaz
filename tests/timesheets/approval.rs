use app::models::CaseMember;
use app::models::legal_case::LegalCase;
use laravel::db;
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::json;
use std::time::Duration;

use super::{DAY, Fixture, band_id, create_http_entry, set_rate, setup};

#[laravel::test]
async fn approval_snapshots_rate_and_reopen_clears_the_snapshot(app: Application) -> laravel::Result<()> {
    let f = setup().await?;
    set_rate(f.firm.id, f.collaborator.id, 35_000).await?;
    app.travel_to("2026-12-04T15:00:00Z".parse::<Timestamp>()?);
    create_http_entry(&app, &f.collaborator, f.legal_case.id, DAY, "50")
        .await
        .assert_redirect();
    let id = query!("SELECT id FROM time_entries WHERE firm_id = {f.firm.id} ORDER BY id DESC LIMIT 1")
        .scalar::<i64>()
        .await?
        .unwrap();
    app.post(format!("/erp/horas/{id}/enviar"))
        .acting_as(&f.collaborator)
        .await
        .assert_redirect();
    assert_approval_is_snapshotted(&app, &f, id).await?;
    assert_reopen_clears_snapshot(&app, &f, id).await;
    app.post(format!("/erp/horas/{id}/aprovacao"))
        .acting_as(&f.admin)
        .await
        .assert_redirect();
    Ok(())
}

async fn assert_approval_is_snapshotted(app: &Application, f: &Fixture, id: i64) -> laravel::Result<()> {
    app.post(format!("/erp/horas/{id}/aprovacao"))
        .acting_as(&f.autonomous)
        .await
        .assert_redirect();
    app.post(format!("/erp/horas/{id}/aprovacao"))
        .acting_as(&f.autonomous)
        .await
        .assert_status(409);
    let approval_audits: i64 = query!(
        "SELECT count(*) FROM activity_log WHERE firm_id = {f.firm.id} AND action = 'time_entry.approved' AND subject_id = {id}"
    )
    .scalar()
    .await?
    .unwrap_or_default();
    assert_eq!(approval_audits, 1);
    let snapshot: i64 =
        query!("SELECT rate_cents_snapshot FROM time_entries WHERE firm_id = {f.firm.id} AND id = {id}")
            .scalar()
            .await?
            .unwrap();
    assert_eq!(snapshot, 35_000);
    set_rate(f.firm.id, f.collaborator.id, 20_000).await?;
    let unchanged: i64 =
        query!("SELECT rate_cents_snapshot FROM time_entries WHERE firm_id = {f.firm.id} AND id = {id}")
            .scalar()
            .await?
            .unwrap();
    assert_eq!(unchanged, 35_000);
    Ok(())
}

async fn assert_reopen_clears_snapshot(app: &Application, f: &Fixture, id: i64) {
    app.post(format!("/erp/horas/{id}/reabrir"))
        .acting_as(&f.collaborator)
        .await
        .assert_status(403);
    app.post(format!("/erp/horas/{id}/reabrir"))
        .acting_as(&f.admin)
        .await
        .assert_redirect();
    app.assert_database_has(
        "time_entries",
        json!({"id":id,"status":"enviado","rate_cents_snapshot":null,"band_code_snapshot":null}),
    )
    .await;
}

#[laravel::test]
async fn blended_rate_is_snapshotted_and_reports_ignore_later_config_changes(app: Application) -> laravel::Result<()> {
    let f = setup().await?;
    set_rate(f.firm.id, f.collaborator.id, 35_000).await?;
    query!(
        "INSERT INTO case_billing_configs (firm_id, legal_case_id, billing_mode, blended_rate_cents, mask_rates)
        VALUES ({f.firm.id}, {f.legal_case.id}, 'blended', 25000, false)"
    )
    .insert()
    .await?;
    create_http_entry(&app, &f.collaborator, f.legal_case.id, DAY, "60")
        .await
        .assert_redirect();
    let id = query!("SELECT id FROM time_entries WHERE firm_id = {f.firm.id} ORDER BY id DESC LIMIT 1")
        .scalar::<i64>()
        .await?
        .unwrap();
    app.post(format!("/erp/horas/{id}/enviar"))
        .acting_as(&f.collaborator)
        .await
        .assert_redirect();
    app.post(format!("/erp/horas/{id}/aprovacao"))
        .acting_as(&f.autonomous)
        .await
        .assert_redirect();
    let snapshot: i64 =
        query!("SELECT rate_cents_snapshot FROM time_entries WHERE firm_id = {f.firm.id} AND id = {id}")
            .scalar()
            .await?
            .unwrap();
    assert_eq!(snapshot, 25_000);

    assert_reports_ignore_later_config(&app, &f).await?;
    Ok(())
}

async fn assert_reports_ignore_later_config(app: &Application, f: &Fixture) -> laravel::Result<()> {
    query!("UPDATE case_billing_configs SET blended_rate_cents = 30000 WHERE firm_id = {f.firm.id} AND legal_case_id = {f.legal_case.id}")
        .update()
        .await?;
    let path = format!(
        "/erp/horas/relatorio?case_id={}&from={DAY}&until={DAY}",
        f.legal_case.id
    );
    let report = app.get(&path).acting_as(&f.admin).await.assert_ok().assert_inertia();
    assert_eq!(report.prop("report.lines.0.rate_cents").unwrap(), "25000");
    assert_eq!(report.prop("report.lines.0.amount_cents").unwrap(), "25000");
    assert_eq!(report.prop("report.total_amount_cents").unwrap(), "25000");
    let csv = app
        .get(format!(
            "/erp/horas/relatorio.csv?case_id={}&from={DAY}&until={DAY}",
            f.legal_case.id
        ))
        .acting_as(&f.admin)
        .await;
    csv.assert_ok();
    assert!(csv.text().contains(r#""1:00","250,00","250,00""#), "{}", csv.text());
    assert!(!csv.text().contains("25000") && !csv.text().contains("300,00"));
    Ok(())
}

#[laravel::test]
async fn approval_prefers_the_case_rate_override_to_the_members_default(app: Application) -> laravel::Result<()> {
    let f = setup().await?;
    set_rate(f.firm.id, f.collaborator.id, 35_000).await?;
    let band = band_id(f.firm.id, "associado_pleno").await?;
    query!(
        "INSERT INTO case_billing_configs (firm_id, legal_case_id, billing_mode, mask_rates)
        VALUES ({f.firm.id}, {f.legal_case.id}, 'por_hora', false)"
    )
    .insert()
    .await?;
    query!(
        "INSERT INTO case_rate_overrides (firm_id, legal_case_id, rate_band_id, rate_cents)
        VALUES ({f.firm.id}, {f.legal_case.id}, {band}, 42000)"
    )
    .insert()
    .await?;
    create_http_entry(&app, &f.collaborator, f.legal_case.id, DAY, "30")
        .await
        .assert_redirect();
    let id = query!("SELECT id FROM time_entries WHERE firm_id = {f.firm.id} ORDER BY id DESC LIMIT 1")
        .scalar::<i64>()
        .await?
        .unwrap();
    app.post(format!("/erp/horas/{id}/enviar"))
        .acting_as(&f.collaborator)
        .await
        .assert_redirect();
    app.post(format!("/erp/horas/{id}/aprovacao"))
        .acting_as(&f.autonomous)
        .await
        .assert_redirect();
    let snapshot: i64 =
        query!("SELECT rate_cents_snapshot FROM time_entries WHERE firm_id = {f.firm.id} AND id = {id}")
            .scalar()
            .await?
            .unwrap();
    assert_eq!(snapshot, 42_000);
    Ok(())
}

#[laravel::test]
async fn approval_waits_for_locked_case_and_rechecks_visibility_before_snapshotting(
    app: Application,
) -> laravel::Result<()> {
    let f = setup().await?;
    set_rate(f.firm.id, f.collaborator.id, 25_000).await?;
    create_http_entry(&app, &f.collaborator, f.legal_case.id, DAY, "60")
        .await
        .assert_redirect();
    let id = query!("SELECT id FROM time_entries WHERE firm_id = {f.firm.id} ORDER BY id DESC LIMIT 1")
        .scalar::<i64>()
        .await?
        .unwrap();
    app.post(format!("/erp/horas/{id}/enviar"))
        .acting_as(&f.collaborator)
        .await
        .assert_redirect();

    let case_b = create_sealed_destination_case(&f).await?;
    approve_while_author_moves_entry(&app, &f, id, case_b.id).await?;
    assert_entry_stayed_pending(&f, id, case_b.id).await?;
    Ok(())
}

async fn create_sealed_destination_case(f: &Fixture) -> laravel::Result<LegalCase> {
    let mut case_b = create!(LegalCase::factory() {
        firm_id: f.firm.id,
        responsible_user_id: None,
    })
    .await?;
    case_b.seal(f.admin.id).await?;
    CaseMember::add(f.firm.id, case_b.id, f.collaborator.id, Some(f.admin.id)).await?;
    Ok(case_b)
}

async fn approve_while_author_moves_entry(
    app: &Application,
    f: &Fixture,
    id: i64,
    destination_id: i64,
) -> laravel::Result<()> {
    let (updated_tx, updated_rx) = tokio::sync::oneshot::channel();
    let (release_tx, release_rx) = tokio::sync::oneshot::channel();
    let firm_id = f.firm.id;
    let move_entry = laravel::task::spawn(async move {
        db::transaction(async |tx| {
            tx.query("UPDATE time_entries SET legal_case_id = $1 WHERE firm_id = $2 AND id = $3")
                .bind(destination_id)
                .bind(firm_id)
                .bind(id)
                .update()
                .await?;
            let _ = updated_tx.send(());
            let _ = release_rx.await;
            Ok(())
        })
        .await
    });
    updated_rx.await.expect("author moved entry within an open transaction");

    assert_approval_waits_for_row_lock(app, f, id, release_tx).await;
    move_entry.await.expect("entry move task joined")?;
    Ok(())
}

async fn assert_approval_waits_for_row_lock(
    app: &Application,
    f: &Fixture,
    id: i64,
    release_tx: tokio::sync::oneshot::Sender<()>,
) {
    let approval = async {
        app.post(format!("/erp/horas/{id}/aprovacao"))
            .acting_as(&f.autonomous)
            .await
    };
    tokio::pin!(approval);
    tokio::select! {
        _ = &mut approval => panic!("approval must wait for the entry row lock"),
        _ = tokio::time::sleep(Duration::from_millis(50)) => {}
    }
    release_tx.send(()).expect("release author transaction");
    let response = approval.await;
    response.assert_status(404);
}

async fn assert_entry_stayed_pending(f: &Fixture, id: i64, destination_id: i64) -> laravel::Result<()> {
    let result: (i64, String) =
        query!("SELECT legal_case_id, status FROM time_entries WHERE firm_id = {f.firm.id} AND id = {id}")
            .select_as()
            .await?
            .into_iter()
            .next()
            .unwrap();
    assert_eq!(result, (destination_id, "enviado".to_string()));
    let audits: i64 = query!(
        "SELECT count(*) FROM activity_log WHERE firm_id = {f.firm.id} AND subject_id = {id} AND action = 'time_entry.approved'"
    )
    .scalar()
    .await?
    .unwrap_or_default();
    assert_eq!(audits, 0);
    Ok(())
}
