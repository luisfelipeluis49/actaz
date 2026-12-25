use super::{date, fixture, issue_invoice, set_regime};
use app::models::{Firm, FirmUser, Profile, User};
use app::services::taxes::{self};
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;

pub(super) async fn grant(profile_user: &User, firm_id: i64, key: &str) -> laravel::Result<()> {
    let profile_id =
        query!("SELECT profile_id FROM firm_user WHERE firm_id = {firm_id} AND user_id = {profile_user.id}")
            .scalar::<i64>()
            .await?
            .expect("membership");
    let permission_id = query!("SELECT id FROM permissions WHERE key = {key}")
        .scalar::<i64>()
        .await?
        .expect("permission");
    query!("INSERT INTO profile_permission (profile_id, permission_id) VALUES ({profile_id}, {permission_id}) ON CONFLICT DO NOTHING")
        .insert()
        .await?;
    Ok(())
}

async fn assert_without_permissions_is_blocked(app: &Application, colaborador: &User) {
    app.get("/erp/adm/impostos")
        .acting_as(colaborador)
        .await
        .assert_status(403);
    app.get("/erp/adm/impostos/config")
        .acting_as(colaborador)
        .await
        .assert_status(403);
    app.get("/erp/adm/impostos/exportacao?month=2027-06")
        .acting_as(colaborador)
        .await
        .assert_status(403);
    app.post("/erp/adm/impostos/conferencias")
        .acting_as(colaborador)
        .form([
            ("month", "2027-06".to_owned()),
            ("profile_revision", "1".to_owned()),
            ("computed_sha256", "0".repeat(64)),
        ])
        .await
        .assert_status(403);
}

async fn assert_viewing_is_not_managing(app: &Application, colaborador: &User) {
    app.get("/erp/adm/impostos?month=2027-06")
        .acting_as(colaborador)
        .await
        .assert_ok();
    app.get("/erp/adm/impostos/config")
        .acting_as(colaborador)
        .await
        .assert_status(403);
    app.get("/erp/adm/impostos/exportacao?month=2027-06")
        .acting_as(colaborador)
        .await
        .assert_status(403);
}

async fn admin_estimate(app: &Application, admin: &User) -> (String, i64) {
    // The administrator sees the estimate, the disclaimer and the private cache headers.
    let page = app
        .get("/erp/adm/impostos?month=2027-06")
        .acting_as(admin)
        .await
        .assert_ok()
        .assert_header("cache-control", "private, no-store")
        .assert_inertia();
    assert_eq!(page.prop("computation.net_due_cents").unwrap(), "163805");
    assert_eq!(
        page.prop("disclaimer").unwrap(),
        "Estimativa — confirme com seu contador."
    );
    let digest = page.prop("computed_sha256").unwrap().as_str().unwrap().to_owned();
    let revision = page.prop("profile_revision").unwrap().as_i64().unwrap();
    (digest, revision)
}

async fn assert_conferir_over_http(app: &Application, admin: &User, revision: i64, digest: String) {
    // Conferir over HTTP: a stale revision is 409, the right values redirect to the snapshot.
    app.post("/erp/adm/impostos/conferencias")
        .acting_as(admin)
        .form([
            ("month", "2027-06".to_owned()),
            ("profile_revision", (revision + 3).to_string()),
            ("computed_sha256", digest.clone()),
        ])
        .await
        .assert_status(409);
    app.post("/erp/adm/impostos/conferencias")
        .acting_as(admin)
        .form([
            ("month", "2027-06".to_owned()),
            ("profile_revision", revision.to_string()),
            ("computed_sha256", digest),
        ])
        .await
        .assert_redirect();
}

#[laravel::test]
async fn permissions_gate_the_page_the_profile_the_snapshot_and_the_csv(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    set_regime(f.firm.id, "lucro_presumido", "competencia").await?;
    issue_invoice(&f, 1_000_000, "2027-06-01").await?;

    // A member without the permissions sees nothing and changes nothing.
    assert_without_permissions_is_blocked(&app, &f.colaborador).await;

    // Viewing is not managing, and the CSV also needs the export permission.
    grant(&f.colaborador, f.firm.id, "impostos.ver").await?;
    assert_viewing_is_not_managing(&app, &f.colaborador).await;

    let (digest, revision) = admin_estimate(&app, &f.admin).await;
    assert_conferir_over_http(&app, &f.admin, revision, digest).await;
    Ok(())
}

async fn second_firm_admin() -> laravel::Result<(Firm, User)> {
    let firm = create!(Firm::factory() { name: "Outro Escritório", slug: "outro-escritorio" }).await?;
    let admin = create!(User::factory() { email: "admin-b@outro.com.br" }).await?;
    let profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first()
        .await?
        .expect("profile");
    create!(FirmUser {
        firm_id: firm.id,
        user_id: admin.id,
        profile_id: profile.id,
        active: true
    })
    .await?;
    Ok((firm, admin))
}

#[laravel::test]
async fn another_firm_never_sees_or_reaches_a_snapshot(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    set_regime(f.firm.id, "lucro_presumido", "competencia").await?;
    issue_invoice(&f, 1_000_000, "2027-06-01").await?;
    let month = date(2027, 6, 1);
    let live = taxes::compute(f.firm.id, month).await?;
    let revision = taxes::profile(f.firm.id).await?.revision;
    let id = taxes::confirm(f.firm.id, f.admin.id, month, revision, &live.digest()).await?;

    let (other, other_admin) = second_firm_admin().await?;
    assert!(taxes::confirmation(other.id, id).await?.is_none());
    assert!(taxes::confirmations(other.id, month).await?.is_empty());
    app.get(format!("/erp/adm/impostos?conferencia={id}"))
        .acting_as(&other_admin)
        .await
        .assert_status(404);
    // The other firm's own estimate holds none of this firm's revenue.
    let other_page = app
        .get("/erp/adm/impostos?month=2027-06")
        .acting_as(&other_admin)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(other_page.prop("computation.gross_revenue_cents").unwrap(), "0");
    assert_eq!(other_page.prop("profile_revision").unwrap().as_i64(), Some(1));
    Ok(())
}

#[laravel::test]
async fn csv_is_guarded_neutralised_and_audited(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    set_regime(f.firm.id, "lucro_presumido", "competencia").await?;
    issue_invoice(&f, 1_000_000, "2027-06-01").await?;
    let response = app
        .get("/erp/adm/impostos/exportacao?month=2027-06")
        .acting_as(&f.admin)
        .await;
    response
        .assert_ok()
        .assert_header_contains("content-disposition", "attachment")
        .assert_header("cache-control", "private, no-store")
        .assert_header("x-content-type-options", "nosniff");
    let body = response.text();
    assert!(body.starts_with("periodo,regime,"));
    assert!(body.contains("\"IRPJ\",320000,150000,48000,15000,33000,\"2027-07-23\""));
    assert!(body.contains("\"CBS\",887995,72800,64646,0,64646,\"2027-07-30\""));
    assert!(!body.contains("PIS") && !body.contains("não calculado"));
    assert!(body.contains("não conferido"));
    assert!(body.contains("estimativa — confirme com seu contador"));
    let logged = query!("SELECT COUNT(*) FROM export_logs WHERE firm_id = {f.firm.id} AND export_kind = 'taxes_month'")
        .scalar::<i64>()
        .await?;
    assert_eq!(logged, Some(1));

    // A cell that starts like a formula is neutralised by the same writer every finance export uses.
    assert_eq!(
        app::services::export_guard::csv_cell("=HYPERLINK(\"x\")"),
        "\"'=HYPERLINK(\"\"x\"\")\""
    );

    // Other months and a malformed month never leak or crash.
    app.get("/erp/adm/impostos/exportacao?month=2027-13")
        .acting_as(&f.admin)
        .await
        .assert_redirect();
    Ok(())
}
