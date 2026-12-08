use app::models::legal_case::LegalCase;
use app::models::sealed_case_view::SURFACE_TIMESHEET;
use app::models::{CaseMember, Contact, Firm, User};
use app::seeders;
use app::services::{invoicing, timesheets};
use laravel::crypt::{Cipher, Encrypted, Encrypter};
use laravel::db::{self, query};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};
use std::time::Duration;

const DAY: &str = "2026-12-04";
const OLD_KEY: &str = "0123456789abcdef0123456789abcdef";

struct Fixture {
    firm: Firm,
    admin: User,
    autonomous: User,
    supervised: User,
    collaborator: User,
    legal_case: LegalCase,
}

async fn setup(app: &Application) -> laravel::Result<Fixture> {
    app.seed(seeders::database).await;
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = user("admin@gammarogoncalves.com.br").await?;
    let autonomous = user("autonomo@gammarogoncalves.com.br").await?;
    let supervised = user("supervisionado@gammarogoncalves.com.br").await?;
    let collaborator = user("colaborador@gammarogoncalves.com.br").await?;
    let legal_case =
        create!(LegalCase::factory() { firm_id: firm.id, responsible_user_id: Some(autonomous.id) }).await?;
    Ok(Fixture {
        firm,
        admin,
        autonomous,
        supervised,
        collaborator,
        legal_case,
    })
}

async fn user(email: &str) -> laravel::Result<User> {
    User::query().filter(User::email.eq(email)).first_or_fail().await
}

async fn member_id(firm_id: i64, user_id: i64) -> laravel::Result<i64> {
    Ok(
        query!("SELECT id FROM firm_user WHERE firm_id = {firm_id} AND user_id = {user_id}")
            .scalar::<i64>()
            .await?
            .expect("seeded membership"),
    )
}

async fn band_id(firm_id: i64, code: &str) -> laravel::Result<i64> {
    Ok(
        query!("SELECT id FROM rate_bands WHERE firm_id = {firm_id} AND code = {code}")
            .scalar::<i64>()
            .await?
            .expect("seeded rate band"),
    )
}

async fn set_rate(firm_id: i64, user_id: i64, rate: i64) -> laravel::Result<()> {
    let membership_id = member_id(firm_id, user_id).await?;
    query!(
        "UPDATE firm_user SET default_hourly_rate_cents = {rate} WHERE firm_id = {firm_id} AND id = {membership_id}"
    )
    .update()
    .await?;
    Ok(())
}

fn time_entry(case_id: i64, date: &str, duration: &str, description: &str) -> Value {
    json!({"legal_case_id":case_id,"worked_on":date,"duration":duration,"description":description,"billable":true})
}

#[allow(clippy::too_many_arguments)]
async fn direct_non_billable_entry(
    firm_id: i64,
    membership_id: i64,
    case_id: i64,
    date: &str,
    minutes: i32,
    status: &str,
    rate: Option<i64>,
    band: Option<&str>,
) -> laravel::Result<i64> {
    let encrypted = timesheets::encrypt_description("Internal non-billable work")?;
    Ok(query!(
        "INSERT INTO time_entries (firm_id, membership_id, legal_case_id, worked_on, minutes, description,
            billable, status, rate_cents_snapshot, band_code_snapshot)
         VALUES ({firm_id}, {membership_id}, {case_id}, {date}::date, {minutes}, {encrypted}, FALSE,
            {status}, {rate}, {band}) RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .expect("inserted non-billable time entry"))
}

async fn create_http_entry(
    app: &Application,
    user: &User,
    legal_case_id: i64,
    date: &str,
    duration: &str,
) -> laravel::testing::TestResponse {
    app.post("/erp/horas")
        .acting_as(user)
        .json(time_entry(legal_case_id, date, duration, "Análise contratual interna"))
        .await
}

#[allow(clippy::too_many_arguments)]
async fn direct_entry(
    firm_id: i64,
    membership_id: i64,
    case_id: i64,
    date: &str,
    minutes: i32,
    description: &str,
    status: &str,
    rate: Option<i64>,
    band: Option<&str>,
) -> laravel::Result<i64> {
    let encrypted = timesheets::encrypt_description(description)?;
    let row = query!(
        "INSERT INTO time_entries (firm_id, membership_id, legal_case_id, worked_on, minutes, description, status,
            rate_cents_snapshot, band_code_snapshot)
         VALUES ({firm_id}, {membership_id}, {case_id}, {date}::date, {minutes}, {encrypted}, {status}, {rate}, {band}) RETURNING id"
    ).scalar::<i64>().await?.expect("inserted time entry");
    Ok(row)
}

#[test]
fn duration_parser_and_half_up_amounts_are_exact() {
    assert_eq!(timesheets::parse_duration("1h30"), Some(90));
    assert_eq!(timesheets::parse_duration("1:30"), Some(90));
    assert_eq!(timesheets::parse_duration("90"), Some(90));
    assert_eq!(timesheets::parse_duration("24:00"), Some(1440));
    assert_eq!(timesheets::parse_duration("1:3"), None);
    assert_eq!(timesheets::parse_duration("1h3"), None);
    assert_eq!(timesheets::parse_duration("1.5"), None);
    assert_eq!(timesheets::parse_duration("1441"), None);
    assert_eq!(timesheets::parse_duration("1:60"), None);
    assert_eq!(timesheets::parse_duration("1h99"), None);
    assert_eq!(timesheets::parse_duration("+1h"), None);
    assert_eq!(timesheets::parse_duration("-30"), None);
    assert_eq!(timesheets::amount_cents(35_000, 50), Some(29_167));
    assert_eq!(timesheets::amount_cents(35_000, 1), Some(583));
}

#[test]
fn csv_formula_prefixes_are_escaped() {
    for prefix in ['=', '+', '-', '@', '\t', '\r'] {
        let cell = timesheets::csv_cell(&format!("{prefix}formula"));
        assert!(cell.starts_with("\"'"));
    }
    assert_eq!(timesheets::csv_cell("safe"), "\"safe\"");
    assert_eq!(timesheets::csv_cell("say \"hi\""), "\"say \"\"hi\"\"\"");
}

#[laravel::test]
async fn duration_validation_and_daily_1440_minute_limit_are_enforced(app: Application) -> laravel::Result<()> {
    let f = setup(&app).await?;
    create_http_entry(&app, &f.supervised, f.legal_case.id, DAY, "30")
        .await
        .assert_redirect();
    create_http_entry(&app, &f.collaborator, f.legal_case.id, DAY, "800")
        .await
        .assert_redirect_to("/erp/horas");
    create_http_entry(&app, &f.collaborator, f.legal_case.id, DAY, "640")
        .await
        .assert_redirect_to("/erp/horas");
    create_http_entry(&app, &f.collaborator, f.legal_case.id, DAY, "1")
        .await
        .assert_status(422);
    create_http_entry(&app, &f.collaborator, f.legal_case.id, "2026-12-03", "1h3")
        .await
        .assert_status(422);
    for invalid in ["1:60", "1h99", "+1h", "-30"] {
        create_http_entry(&app, &f.collaborator, f.legal_case.id, "2026-12-03", invalid)
            .await
            .assert_status(422);
    }
    let total: i64 = query!("SELECT SUM(minutes) FROM time_entries WHERE firm_id = {f.firm.id} AND membership_id = (SELECT id FROM firm_user WHERE firm_id = {f.firm.id} AND user_id = {f.collaborator.id}) AND worked_on = {DAY}::date")
        .scalar().await?.unwrap_or_default();
    assert_eq!(total, 1440);
    Ok(())
}

#[laravel::test]
async fn concurrent_daily_inserts_cannot_exceed_1440_minutes(app: Application) -> laravel::Result<()> {
    let f = setup(&app).await?;
    let member = &f.collaborator;
    let case_id = f.legal_case.id;
    let (first, second) = tokio::join!(
        Box::pin(async { create_http_entry(&app, member, case_id, DAY, "800").await }),
        Box::pin(async { create_http_entry(&app, member, case_id, DAY, "800").await }),
    );
    let statuses = [first.status(), second.status()];
    assert_eq!(
        statuses.iter().filter(|status| **status == 302).count(),
        1,
        "{statuses:?}"
    );
    assert_eq!(
        statuses.iter().filter(|status| **status == 422).count(),
        1,
        "{statuses:?}"
    );
    let total: i64 = query!("SELECT COALESCE(SUM(minutes), 0) FROM time_entries WHERE firm_id = {f.firm.id} AND membership_id = (SELECT id FROM firm_user WHERE firm_id = {f.firm.id} AND user_id = {member.id}) AND worked_on = {DAY}::date")
        .scalar().await?.unwrap_or_default();
    assert_eq!(total, 800);
    Ok(())
}

#[laravel::test]
async fn approval_snapshots_rate_and_reopen_clears_the_snapshot(app: Application) -> laravel::Result<()> {
    let f = setup(&app).await?;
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
    app.post(format!("/erp/horas/{id}/aprovacao"))
        .acting_as(&f.admin)
        .await
        .assert_redirect();
    Ok(())
}

#[laravel::test]
async fn blended_rate_is_snapshotted_and_reports_ignore_later_config_changes(app: Application) -> laravel::Result<()> {
    let f = setup(&app).await?;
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
    assert!(csv.text().contains("25000"));
    assert!(!csv.text().contains("30000"));
    Ok(())
}

#[laravel::test]
async fn approval_prefers_the_case_rate_override_to_the_members_default(app: Application) -> laravel::Result<()> {
    let f = setup(&app).await?;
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
    let f = setup(&app).await?;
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

    let mut case_b = create!(LegalCase::factory() {
        firm_id: f.firm.id,
        responsible_user_id: None,
    })
    .await?;
    case_b.seal(f.admin.id).await?;
    CaseMember::add(f.firm.id, case_b.id, f.collaborator.id, Some(f.admin.id)).await?;

    let (updated_tx, updated_rx) = tokio::sync::oneshot::channel();
    let (release_tx, release_rx) = tokio::sync::oneshot::channel();
    let firm_id = f.firm.id;
    let destination_id = case_b.id;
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
    move_entry.await.expect("entry move task joined")?;

    let result: (i64, String) =
        query!("SELECT legal_case_id, status FROM time_entries WHERE firm_id = {f.firm.id} AND id = {id}")
            .select_as()
            .await?
            .into_iter()
            .next()
            .unwrap();
    assert_eq!(result, (case_b.id, "enviado".to_string()));
    let audits: i64 = query!(
        "SELECT count(*) FROM activity_log WHERE firm_id = {f.firm.id} AND subject_id = {id} AND action = 'time_entry.approved'"
    )
    .scalar()
    .await?
    .unwrap_or_default();
    assert_eq!(audits, 0);
    Ok(())
}

#[laravel::test]
async fn entry_mutations_require_visibility_to_current_and_destination_cases(app: Application) -> laravel::Result<()> {
    let f = setup(&app).await?;
    let membership = member_id(f.firm.id, f.collaborator.id).await?;
    let mut hidden_for_author = create!(LegalCase::factory() {
        firm_id: f.firm.id,
        responsible_user_id: None,
    })
    .await?;
    hidden_for_author.seal(f.autonomous.id).await?;
    let mut hidden_for_approver = create!(LegalCase::factory() {
        firm_id: f.firm.id,
        responsible_user_id: None,
    })
    .await?;
    hidden_for_approver.seal(f.collaborator.id).await?;

    let edit_id = direct_entry(
        f.firm.id,
        membership,
        hidden_for_author.id,
        DAY,
        20,
        "entry hidden from author",
        "rascunho",
        None,
        None,
    )
    .await?;
    let delete_id = direct_entry(
        f.firm.id,
        membership,
        hidden_for_author.id,
        DAY,
        20,
        "entry hidden from author",
        "rascunho",
        None,
        None,
    )
    .await?;
    let submit_id = direct_entry(
        f.firm.id,
        membership,
        hidden_for_author.id,
        DAY,
        20,
        "entry hidden from author",
        "rascunho",
        None,
        None,
    )
    .await?;
    let reopen_id = direct_entry(
        f.firm.id,
        membership,
        hidden_for_author.id,
        DAY,
        20,
        "entry hidden from author",
        "aprovado",
        Some(25_000),
        Some("associado_pleno"),
    )
    .await?;
    let approve_id = direct_entry(
        f.firm.id,
        membership,
        hidden_for_approver.id,
        DAY,
        20,
        "entry hidden from approver",
        "enviado",
        None,
        None,
    )
    .await?;
    create_http_entry(&app, &f.collaborator, f.legal_case.id, DAY, "20")
        .await
        .assert_redirect();
    let destination_id = query!("SELECT id FROM time_entries WHERE firm_id = {f.firm.id} AND legal_case_id = {f.legal_case.id} ORDER BY id DESC LIMIT 1")
        .scalar::<i64>()
        .await?
        .unwrap();

    query!(
        "DELETE FROM profile_permission WHERE profile_id = (SELECT id FROM profiles WHERE name = 'Administrator')
        AND permission_id = (SELECT id FROM permissions WHERE key = 'law.cases.all.view')"
    )
    .delete()
    .await?;

    app.put(format!("/erp/horas/{edit_id}"))
        .acting_as(&f.collaborator)
        .json(json!({"worked_on":DAY,"duration":"25","description":"Mudança"}))
        .await
        .assert_status(404);
    app.delete(format!("/erp/horas/{delete_id}"))
        .acting_as(&f.collaborator)
        .await
        .assert_status(404);
    app.post(format!("/erp/horas/{submit_id}/enviar"))
        .acting_as(&f.collaborator)
        .await
        .assert_status(404);
    app.post(format!("/erp/horas/{approve_id}/aprovacao"))
        .acting_as(&f.autonomous)
        .await
        .assert_status(404);
    app.post(format!("/erp/horas/{reopen_id}/reabrir"))
        .acting_as(&f.admin)
        .await
        .assert_status(404);
    app.put(format!("/erp/horas/{destination_id}"))
        .acting_as(&f.collaborator)
        .json(json!({
            "legal_case_id":hidden_for_author.id,
            "worked_on":DAY,
            "duration":"25",
            "description":"Destino não visível",
            "billable":true
        }))
        .await
        .assert_status(404);
    Ok(())
}

#[laravel::test]
async fn only_author_edits_or_deletes_draft_and_sent_entries_and_approval_is_scoped(
    app: Application,
) -> laravel::Result<()> {
    let f = setup(&app).await?;
    set_rate(f.firm.id, f.collaborator.id, 25_000).await?;
    create_http_entry(&app, &f.collaborator, f.legal_case.id, DAY, "30")
        .await
        .assert_redirect();
    let id = query!("SELECT id FROM time_entries WHERE firm_id = {f.firm.id} ORDER BY id DESC LIMIT 1")
        .scalar::<i64>()
        .await?
        .unwrap();
    app.put(format!("/erp/horas/{id}"))
        .acting_as(&f.autonomous)
        .json(json!({"worked_on":DAY,"duration":"20","description":"Outra atividade"}))
        .await
        .assert_status(403);
    app.put(format!("/erp/horas/{id}"))
        .acting_as(&f.collaborator)
        .json(json!({"worked_on":DAY,"duration":"25","description":"Atividade ajustada"}))
        .await
        .assert_redirect();
    app.delete(format!("/erp/horas/{id}"))
        .acting_as(&f.autonomous)
        .await
        .assert_status(403);
    app.delete(format!("/erp/horas/{id}"))
        .acting_as(&f.collaborator)
        .await
        .assert_redirect();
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
    app.put(format!("/erp/horas/{id}"))
        .acting_as(&f.collaborator)
        .json(json!({"worked_on":DAY,"duration":"20","description":"Atividade enviada ajustada"}))
        .await
        .assert_redirect();
    app.post(format!("/erp/horas/{id}/aprovacao"))
        .acting_as(&f.collaborator)
        .await
        .assert_status(403);
    app.post(format!("/erp/horas/{id}/aprovacao"))
        .acting_as(&f.autonomous)
        .await
        .assert_redirect();
    app.delete(format!("/erp/horas/{id}"))
        .acting_as(&f.collaborator)
        .await
        .assert_status(403);
    Ok(())
}

#[laravel::test]
async fn faturado_rows_reject_sql_update_and_delete(app: Application) -> laravel::Result<()> {
    let f = setup(&app).await?;
    let client = create!(Contact::factory() { firm_id: f.firm.id, contact_type: "client", status: "active" }).await?;
    query!("UPDATE legal_cases SET contact_id={client.id} WHERE firm_id={f.firm.id} AND id={f.legal_case.id}")
        .update()
        .await?;
    let membership = member_id(f.firm.id, f.collaborator.id).await?;
    let band = "associado_pleno";
    let id = direct_entry(
        f.firm.id,
        membership,
        f.legal_case.id,
        DAY,
        20,
        "Internal note",
        "aprovado",
        Some(25_000),
        Some(band),
    )
    .await?;
    let draft =
        invoicing::create_draft(f.firm.id, client.id, &[id], "2026-12-01", false, None, None, f.admin.id).await?;
    let category =
        query!("SELECT id FROM finance_categories WHERE firm_id={f.firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    invoicing::emit(f.firm.id, draft, category, "2026-12-31", DAY, f.admin.id).await?;
    let rotated_description = timesheets::encrypt_description("Ciphertext rotated")?;
    db::transaction(async |tx| {
        tx.query("SET LOCAL actaz.timesheets_key_rotation = 'on'")
            .statement()
            .await?;
        tx.query("UPDATE time_entries SET description = $1 WHERE firm_id = $2 AND id = $3")
            .bind(rotated_description)
            .bind(f.firm.id)
            .bind(id)
            .update()
            .await?;
        Ok(())
    })
    .await?;
    assert!(
        query!("UPDATE time_entries SET minutes = 21 WHERE firm_id = {f.firm.id} AND id = {id}")
            .update()
            .await
            .is_err()
    );
    let rotation_mutation = db::transaction(async |tx| {
        tx.query("SET LOCAL actaz.timesheets_key_rotation = 'on'")
            .statement()
            .await?;
        tx.query("UPDATE time_entries SET minutes = 21 WHERE firm_id = $1 AND id = $2")
            .bind(f.firm.id)
            .bind(id)
            .update()
            .await
    })
    .await;
    assert!(rotation_mutation.is_err(), "rotation must not change billed minutes");
    assert!(
        query!("DELETE FROM time_entries WHERE firm_id = {f.firm.id} AND id = {id}")
            .delete()
            .await
            .is_err()
    );
    Ok(())
}

#[laravel::test]
async fn sealed_case_logging_returns_404_without_visibility_and_records_authorized_views(
    app: Application,
) -> laravel::Result<()> {
    let f = setup(&app).await?;
    let mut legal_case = LegalCase::find_or_fail(f.legal_case.id).await?;
    legal_case.seal(f.admin.id).await?;
    create_http_entry(&app, &f.collaborator, legal_case.id, DAY, "60")
        .await
        .assert_status(404);
    create_http_entry(&app, &f.supervised, legal_case.id, DAY, "60")
        .await
        .assert_status(404);
    create_http_entry(&app, &f.admin, legal_case.id, DAY, "60")
        .await
        .assert_redirect();
    let count: i64 = query!("SELECT count(*) FROM sealed_case_views WHERE firm_id = {f.firm.id} AND legal_case_id = {legal_case.id} AND surface = {SURFACE_TIMESHEET}")
        .scalar().await?.unwrap_or_default();
    assert_eq!(count, 1);
    Ok(())
}

#[laravel::test]
async fn cross_firm_case_entry_and_membership_ids_return_404_before_other_validation(
    app: Application,
) -> laravel::Result<()> {
    let f = setup(&app).await?;
    let other_firm = Firm::factory().create().await?;
    let other_case = create!(LegalCase::factory() { firm_id: other_firm.id }).await?;
    let other_member = query!(
        "INSERT INTO firm_user (firm_id, user_id, profile_id, active)
         SELECT {other_firm.id}, {f.admin.id}, id, true FROM profiles WHERE name = 'Administrator' RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let other_entry = direct_entry(
        other_firm.id,
        other_member,
        other_case.id,
        DAY,
        30,
        "private",
        "rascunho",
        None,
        None,
    )
    .await?;
    app.post("/erp/horas")
        .acting_as(&f.admin)
        .json(json!({"legal_case_id":other_case.id,"duration":"invalid","billable":"not-a-bool"}))
        .await
        .assert_status(404);
    app.put(format!("/erp/horas/{other_entry}"))
        .acting_as(&f.admin)
        .json(json!({"duration":"invalid"}))
        .await
        .assert_status(404);
    app.post("/erp/horas/tarifas/membros")
        .acting_as(&f.admin)
        .json(json!({"membership_id":other_member,"hourly_rate_cents":"bad"}))
        .await
        .assert_status(404);
    Ok(())
}

#[laravel::test]
async fn billable_false_survives_the_form_handler_round_trip(app: Application) -> laravel::Result<()> {
    let f = setup(&app).await?;
    app.post("/erp/horas")
        .acting_as(&f.collaborator)
        .form([
            ("legal_case_id", f.legal_case.id.to_string()),
            ("worked_on", DAY.to_string()),
            ("duration", "45".to_string()),
            ("description", "Atividade interna não faturável".to_string()),
            ("billable", "false".to_string()),
        ])
        .await
        .assert_redirect();
    let billable: bool =
        query!("SELECT billable FROM time_entries WHERE firm_id = {f.firm.id} ORDER BY id DESC LIMIT 1")
            .scalar()
            .await?
            .expect("created time entry");
    assert!(!billable);
    Ok(())
}

#[laravel::test]
async fn non_administrator_props_omit_every_rate_and_amount_field(app: Application) -> laravel::Result<()> {
    let f = setup(&app).await?;
    set_rate(f.firm.id, f.collaborator.id, 40_000).await?;
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date().to_string();
    create_http_entry(&app, &f.collaborator, f.legal_case.id, &today, "60")
        .await
        .assert_redirect();
    let response = app.get("/erp/horas").acting_as(&f.collaborator).await;
    let props = response.assert_ok().assert_inertia().prop("entries.0").unwrap().clone();
    assert!(props.get("rate_cents").is_none());
    assert!(props.get("amount_cents").is_none());
    assert!(props.get("band_code").is_none());
    Ok(())
}

#[laravel::test]
async fn only_administrators_manage_rate_bands_and_member_rates(app: Application) -> laravel::Result<()> {
    let f = setup(&app).await?;
    app.get("/erp/horas/tarifas")
        .acting_as(&f.autonomous)
        .await
        .assert_status(403);
    app.get("/erp/horas/tarifas")
        .acting_as(&f.admin)
        .await
        .assert_ok()
        .assert_inertia();
    app.post("/erp/horas/tarifas/faixas")
        .acting_as(&f.autonomous)
        .json(json!({"code":"consultor","name":"Consultor"}))
        .await
        .assert_status(403);
    app.post("/erp/horas/tarifas/faixas")
        .acting_as(&f.admin)
        .json(json!({"code":"consultor","name":"Consultor"}))
        .await
        .assert_redirect();
    let band = query!("SELECT id FROM rate_bands WHERE firm_id = {f.firm.id} AND code = 'consultor'")
        .scalar::<i64>()
        .await?
        .unwrap();
    app.post("/erp/horas/tarifas/faixas")
        .acting_as(&f.admin)
        .json(json!({"rate_band_id":band,"name":"Consultoria"}))
        .await
        .assert_redirect();
    app.assert_database_has(
        "rate_bands",
        json!({"id":band,"firm_id":f.firm.id,"name":"Consultoria"}),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn client_report_masks_rates_names_and_internal_descriptions_in_all_modes(
    app: Application,
) -> laravel::Result<()> {
    let f = setup(&app).await?;
    let admin_member = member_id(f.firm.id, f.admin.id).await?;
    let collaborator_member = member_id(f.firm.id, f.collaborator.id).await?;
    let junior_band = band_id(f.firm.id, "associado_junior").await?;
    query!(
        "UPDATE firm_user SET default_hourly_rate_cents = 35_000 WHERE firm_id = {f.firm.id} AND id = {admin_member}"
    )
    .update()
    .await?;
    query!("UPDATE firm_user SET rate_band_id = {junior_band}, default_hourly_rate_cents = 20_000 WHERE firm_id = {f.firm.id} AND id = {collaborator_member}").update().await?;
    query!(
        "UPDATE legal_cases SET contracted_fee_cents = 100_000 WHERE firm_id = {f.firm.id} AND id = {f.legal_case.id}"
    )
    .update()
    .await?;
    direct_entry(
        f.firm.id,
        admin_member,
        f.legal_case.id,
        DAY,
        60,
        "Sensitive internal detail",
        "aprovado",
        Some(35_000),
        Some("associado_pleno"),
    )
    .await?;
    direct_entry(
        f.firm.id,
        collaborator_member,
        f.legal_case.id,
        DAY,
        60,
        "Another private detail",
        "aprovado",
        Some(20_000),
        Some("associado_junior"),
    )
    .await?;
    query!("INSERT INTO case_billing_configs (firm_id, legal_case_id, billing_mode, mask_rates) VALUES ({f.firm.id}, {f.legal_case.id}, 'por_hora', false)").insert().await?;
    let path = format!(
        "/erp/horas/relatorio?case_id={}&from={DAY}&until={DAY}",
        f.legal_case.id
    );
    let unmasked = app.get(&path).acting_as(&f.admin).await.assert_ok().assert_inertia();
    assert_eq!(
        unmasked.prop("report.lines.0.member_name").unwrap(),
        "Administrador Demo"
    );
    assert!(unmasked.prop("report.lines.0.rate_cents").unwrap().is_string());
    assert_eq!(
        unmasked.prop("report.lines.0.description").unwrap(),
        "Atividade jurídica"
    );
    assert_eq!(unmasked.prop("report.warning").unwrap(), false);

    for mode in ["fixo", "mensal", "blended"] {
        let blended: Option<i64> = if mode == "blended" { Some(25_000) } else { None };
        query!("UPDATE case_billing_configs SET billing_mode = {mode}, blended_rate_cents = {blended}, mask_rates = true WHERE firm_id = {f.firm.id} AND legal_case_id = {f.legal_case.id}").update().await?;
        let report = app.get(&path).acting_as(&f.admin).await.assert_ok().assert_inertia();
        assert_eq!(report.prop("report.warning").unwrap(), false);
        assert!(report.prop("report.lines.0.member_name").unwrap().is_null());
        assert!(report.prop("report.lines.0.rate_cents").unwrap().is_null());
        assert!(report.prop("report.lines.0.amount_cents").unwrap().is_null());
        assert_eq!(report.prop("report.lines.0.band").unwrap().as_str().unwrap(), "");
        assert!(
            report
                .prop("report.lines.0.description")
                .unwrap()
                .as_str()
                .unwrap()
                .contains("Atividade jurídica")
        );
        if mode == "fixo" || mode == "mensal" {
            assert_eq!(report.prop("report.total_amount_cents").unwrap(), "100000");
        }
        if mode == "blended" {
            assert_eq!(report.prop("report.total_amount_cents").unwrap(), "55000");
        }
    }
    query!("UPDATE case_billing_configs SET billing_mode = 'por_hora', blended_rate_cents = NULL, mask_rates = true WHERE firm_id = {f.firm.id} AND legal_case_id = {f.legal_case.id}").update().await?;
    let masked_hourly = app.get(&path).acting_as(&f.admin).await.assert_ok().assert_inertia();
    assert_eq!(masked_hourly.prop("report.warning").unwrap(), true);
    assert_eq!(
        masked_hourly
            .prop("report.subtotals")
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert!(masked_hourly.prop("report.lines.0.member_name").unwrap().is_null());
    let config = app
        .get(format!("/erp/horas/processos/{}/configuracao", f.legal_case.id))
        .acting_as(&f.admin)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(config.prop("warning").unwrap(), true);
    let csv = app
        .get(format!(
            "/erp/horas/relatorio.csv?case_id={}&from={DAY}&until={DAY}",
            f.legal_case.id
        ))
        .acting_as(&f.admin)
        .await;
    csv.assert_ok().assert_download("relatorio-horas.csv");
    assert!(!csv.text().contains("Administrador Demo"));
    assert!(!csv.text().contains("Sensitive internal detail"));
    assert!(!csv.text().contains("Atenção"));
    Ok(())
}

#[laravel::test]
async fn non_billable_entries_keep_hours_but_have_zero_amount_and_do_not_enter_totals(
    app: Application,
) -> laravel::Result<()> {
    let f = setup(&app).await?;
    let member = member_id(f.firm.id, f.collaborator.id).await?;
    direct_entry(
        f.firm.id,
        member,
        f.legal_case.id,
        DAY,
        60,
        "Billable work",
        "aprovado",
        Some(35_000),
        Some("associado_pleno"),
    )
    .await?;
    direct_non_billable_entry(
        f.firm.id,
        member,
        f.legal_case.id,
        DAY,
        30,
        "aprovado",
        Some(35_000),
        Some("associado_pleno"),
    )
    .await?;
    direct_entry(
        f.firm.id,
        member,
        f.legal_case.id,
        DAY,
        90,
        "Submitted work",
        "enviado",
        None,
        None,
    )
    .await?;
    let path = format!(
        "/erp/horas/relatorio?case_id={}&from={DAY}&until={DAY}",
        f.legal_case.id
    );
    let report = app.get(&path).acting_as(&f.admin).await.assert_ok().assert_inertia();
    assert_eq!(report.prop("report.total_hours").unwrap(), "1:30");
    assert_eq!(report.prop("report.billable_hours").unwrap(), "1:00");
    assert_eq!(report.prop("report.non_billable_hours").unwrap(), "0:30");
    assert_eq!(report.prop("report.total_amount_cents").unwrap(), "35000");
    assert_eq!(report.prop("report.lines.1.billable").unwrap(), false);
    assert_eq!(report.prop("report.lines.1.amount_cents").unwrap(), "0");
    assert_eq!(report.prop("report.lines").unwrap().as_array().unwrap().len(), 2);
    let csv = app
        .get(format!(
            "/erp/horas/relatorio.csv?case_id={}&from={DAY}&until={DAY}",
            f.legal_case.id
        ))
        .acting_as(&f.admin)
        .await;
    csv.assert_ok();
    assert!(csv.text().contains("Não faturável"));
    assert!(csv.text().contains("Horas não faturáveis"));
    Ok(())
}

#[laravel::test]
async fn activity_metadata_contains_only_entry_id_and_status(app: Application) -> laravel::Result<()> {
    let f = setup(&app).await?;
    create_http_entry(&app, &f.collaborator, f.legal_case.id, DAY, "42")
        .await
        .assert_redirect();
    let metadata: Value =
        query!("SELECT metadata FROM activity_log WHERE firm_id = {f.firm.id} AND action = 'time_entry.created'")
            .scalar()
            .await?
            .unwrap();
    assert_eq!(metadata["status"], "rascunho");
    assert!(metadata["id"].is_i64());
    assert_eq!(metadata.as_object().unwrap().len(), 2);
    assert!(metadata.get("description").is_none());
    assert!(metadata.get("minutes").is_none());
    assert!(metadata.get("amount").is_none());
    Ok(())
}

fn app_with_previous_key() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", OLD_KEY)
        .create()
}

#[laravel::test(app = app_with_previous_key)]
async fn descriptions_are_encrypted_at_rest_and_rotated(app: Application) -> laravel::Result<()> {
    let f = setup(&app).await?;
    let member = member_id(f.firm.id, f.collaborator.id).await?;
    let prior = Encrypter::new(OLD_KEY, Cipher::Aes256Cbc)?.encrypt_string("rotation target")?;
    let id = query!("INSERT INTO time_entries (firm_id, membership_id, legal_case_id, worked_on, minutes, description) VALUES ({f.firm.id}, {member}, {f.legal_case.id}, {DAY}::date, 10, {prior}) RETURNING id")
        .scalar::<i64>().await?.unwrap();
    let raw: String = query!("SELECT description FROM time_entries WHERE firm_id = {f.firm.id} AND id = {id}")
        .scalar()
        .await?
        .unwrap();
    assert!(!raw.contains("rotation target"));
    app.command("sealed:rotate-keys").await.assert_successful();
    let encrypted: Encrypted<String> =
        query!("SELECT description FROM time_entries WHERE firm_id = {f.firm.id} AND id = {id}")
            .scalar()
            .await?
            .unwrap();
    assert!(!encrypted.uses_previous_key());
    assert_eq!(encrypted.as_str(), "rotation target");
    Ok(())
}
