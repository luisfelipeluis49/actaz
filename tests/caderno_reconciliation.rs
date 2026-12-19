//! DJEN caderno reconciliation (#89): streaming scan, SHA-256 check, in-memory prefilter, import of missed items
//! only, LGPD discard of everything else, audit rows and the admin page. Cadernos are synthetic ZIPs built in the
//! test from the anonymised fixtures; no HTTP at all.

use app::jobs::ReconcileCadernos;
use app::models::{
    CadernoRun, Firm, FirmUser, LegalCase, MemberOabRegistration, Profile, Publication, PublicationRevision, User,
};
use app::services::publications::caderno::build_test_zip;
use app::services::publications::djen::{SOURCE_KEY, parse_item};
use app::services::publications::import::import_items;
use app::services::publications::reconciliation::{FakeCadernoSource, reconcile_tribunal, tribunals_by_firm};
use laravel::http::client;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil::date;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const PAGE: &str = include_str!("fixtures/djen/comunicacao.json");
const CASE_NUMBER: &str = "1000123-35.2024.8.26.0100";

struct World {
    firm_a: Firm,
    admin_a: User,
    case_a: LegalCase,
    firm_b: Firm,
    admin_b: User,
}

/// Firm B, whose administrator is an active member and has no publications.
async fn seed_firm_b() -> laravel::Result<(Firm, User)> {
    let firm_b = create!(Firm::factory() {
        name: "Outro Escritório",
        slug: "outro-escritorio",
    })
    .await?;
    let admin_b = create!(User::factory() { email: "admin-b@outro.com.br" }).await?;
    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first()
        .await?
        .expect("profile");
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: admin_b.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;
    Ok((firm_b, admin_b))
}

async fn world() -> laravel::Result<World> {
    let firm_a = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm");
    let admin_a = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("seeded admin");
    let case_a = create!(LegalCase::factory() {
        firm_id: firm_a.id,
        title: "Ação de Cobrança A",
        case_number: Some(CASE_NUMBER.to_string()),
    })
    .await?;
    create!(MemberOabRegistration::factory() {
        firm_id: firm_a.id,
        user_id: admin_a.id,
        number: "999001",
        state: "SP",
    })
    .await?;

    let (firm_b, admin_b) = seed_firm_b().await?;

    Ok(World {
        firm_a,
        admin_a,
        case_a,
        firm_b,
        admin_b,
    })
}

/// The fixture's three items: #1 is the firm's case (CNJ), #2 names the firm's lawyer (OAB 999001/SP) in another
/// tribunal's case, #3 is a third party's and must be discarded.
fn items() -> Vec<Value> {
    let page: Value = serde_json::from_str(PAGE).expect("fixture");
    page["items"].as_array().cloned().expect("items")
}

fn caderno(items: Vec<Value>) -> (Vec<u8>, String) {
    let zip = build_test_zip(&[(
        "TJSP-D-2026-12-02_1.json",
        json!({ "count": items.len(), "items": items }),
    )]);
    let sha = hex::encode(Sha256::digest(&zip));
    (zip, sha)
}

fn source_with(items: Vec<Value>) -> FakeCadernoSource {
    let total = items.len() as u64;
    let (zip, sha) = caderno(items);
    FakeCadernoSource::default().with_file("TJSP", zip, total, &sha)
}

async fn stored(firm_id: i64, source_id: &str) -> laravel::Result<bool> {
    Publication::query()
        .filter(
            Publication::firm_id.eq(firm_id)
                & Publication::source.eq(SOURCE_KEY)
                & Publication::source_id.eq(source_id),
        )
        .exists()
        .await
}

/// The targeted queries (#27) already brought item #1.
async fn import_first_item(firm_id: i64) -> laravel::Result<()> {
    let first = parse_item(&items()[0]).expect("item");
    import_items(SOURCE_KEY, firm_id, &[first]).await?;
    Ok(())
}

/// Nothing from the third party is stored anywhere (LGPD), and firm B received no publication.
async fn assert_nothing_stored_for_others(firm_b_id: i64) -> laravel::Result<()> {
    // LGPD: the third party's communication is stored nowhere.
    assert_eq!(
        Publication::query()
            .filter(Publication::source_id.eq("900000003"))
            .count()
            .await?,
        0
    );
    assert_eq!(
        Publication::query()
            .filter(Publication::firm_id.eq(firm_b_id))
            .count()
            .await?,
        0
    );
    Ok(())
}

#[laravel::test]
async fn imports_only_what_the_targeted_queries_missed_and_discards_the_rest(_: Application) -> laravel::Result<()> {
    let w = world().await?;
    import_first_item(w.firm_a.id).await?;

    let runs = reconcile_tribunal(
        &source_with(items()),
        "TJSP",
        date(2026, 12, 2),
        &[w.firm_a.id, w.firm_b.id],
    )
    .await?;

    let a = &runs[0];
    assert_eq!(a.status, "ok");
    assert_eq!(a.hash_ok, Some(true));
    assert_eq!(a.items_scanned, 3);
    assert_eq!((a.items_matched, a.matched_by_cnj, a.matched_by_oab), (2, 1, 1));
    assert_eq!((a.items_already_imported, a.items_missed), (1, 1));
    assert!(a.bytes > 0);
    assert!(stored(w.firm_a.id, "900000002").await?, "missed item imported");

    // One download served both firms; firm B has nothing in it.
    let b = &runs[1];
    assert_eq!(b.firm_id, w.firm_b.id);
    assert_eq!((b.items_scanned, b.items_matched, b.items_missed), (3, 0, 0));
    assert_nothing_stored_for_others(w.firm_b.id).await?;

    // A second pass finds nothing new.
    let again = reconcile_tribunal(&source_with(items()), "TJSP", date(2026, 12, 2), &[w.firm_a.id]).await?;
    assert_eq!((again[0].items_already_imported, again[0].items_missed), (2, 0));
    assert_eq!(CadernoRun::query().count().await?, 3);

    Ok(())
}

#[laravel::test]
async fn a_caderno_copy_never_revises_an_already_imported_publication(_: Application) -> laravel::Result<()> {
    let w = world().await?;
    import_first_item(w.firm_a.id).await?;
    let revisions = PublicationRevision::query().count().await?;

    let mut changed = items();
    changed[0]["texto"] = json!("Texto sintético diferente na cópia do caderno.");
    reconcile_tribunal(&source_with(changed), "TJSP", date(2026, 12, 2), &[w.firm_a.id]).await?;

    assert_eq!(PublicationRevision::query().count().await?, revisions);

    Ok(())
}

#[laravel::test]
async fn a_hash_mismatch_imports_nothing(_: Application) -> laravel::Result<()> {
    let w = world().await?;
    let (zip, _) = caderno(items());
    let source = FakeCadernoSource::default().with_file("TJSP", zip, 3, &"0".repeat(64));

    let runs = reconcile_tribunal(&source, "TJSP", date(2026, 12, 2), &[w.firm_a.id]).await?;

    assert_eq!(runs[0].status, "hash_mismatch");
    assert_eq!(runs[0].hash_ok, Some(false));
    assert_eq!(runs[0].items_missed, 0);
    assert_eq!(Publication::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_broken_file_or_an_empty_day_is_recorded(_: Application) -> laravel::Result<()> {
    let w = world().await?;
    let garbage = b"definitely not a zip".to_vec();
    let sha = hex::encode(Sha256::digest(&garbage));
    let source = FakeCadernoSource::default().with_file("TJSP", garbage, 3, &sha);

    let failed = reconcile_tribunal(&source, "TJSP", date(2026, 12, 2), &[w.firm_a.id]).await?;
    assert_eq!(failed[0].status, "failed");
    assert_eq!(failed[0].error.as_deref(), Some("not a ZIP file"));

    let empty = reconcile_tribunal(&source, "TRT2", date(2026, 12, 2), &[w.firm_a.id]).await?;
    assert_eq!(empty[0].status, "empty");
    assert_eq!(empty[0].error, None);
    assert_eq!(Publication::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn sealed_cases_still_match_by_cnj_number(_: Application) -> laravel::Result<()> {
    let mut w = world().await?;
    w.case_a.seal(w.admin_a.id).await?;

    let runs = reconcile_tribunal(&source_with(items()), "TJSP", date(2026, 12, 2), &[w.firm_a.id]).await?;

    assert_eq!(runs[0].matched_by_cnj, 1);
    assert!(stored(w.firm_a.id, "900000001").await?);

    Ok(())
}

#[laravel::test]
async fn tribunals_come_from_each_firms_active_cases(_: Application) -> laravel::Result<()> {
    let w = world().await?;
    create!(LegalCase::factory() {
        firm_id: w.firm_b.id,
        title: "Trabalhista B",
        case_number: Some("0001234-32.2023.5.02.0001".to_string()),
    })
    .await?;
    create!(LegalCase::factory() {
        firm_id: w.firm_b.id,
        title: "Encerrado B",
        case_number: Some("5000001-34.2025.4.03.6100".to_string()),
        status: "closed",
    })
    .await?;

    let map = tribunals_by_firm().await?;

    assert_eq!(map.get("TJSP"), Some(&vec![w.firm_a.id]));
    assert_eq!(map.get("TRT2"), Some(&vec![w.firm_b.id]));
    assert_eq!(map.get("TRF3"), None, "closed cases do not count");

    Ok(())
}

fn import_on() -> Application {
    app::testing::configure()
        .with_env("DJEN_IMPORT_ENABLED", "true")
        .create()
}

#[laravel::test(app = import_on)]
async fn turning_the_import_on_never_downloads_cadernos(app: Application) -> laravel::Result<()> {
    world().await?;
    let http = client::fake().prevent_stray_requests();

    // F1 (#107): the import on (its default) never turns the caderno on; DJEN_CADERNO_ENABLED stays unset.
    app.job(ReconcileCadernos::default()).await.assert_succeeded();

    http.assert_nothing_sent();
    assert_eq!(CadernoRun::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn administrators_see_their_firms_runs(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    reconcile_tribunal(&source_with(items()), "TJSP", date(2026, 12, 2), &[w.firm_a.id]).await?;

    app.get("/erp/juridico/reconciliacao-cadernos")
        .acting_as(&w.admin_a)
        .await
        .assert_inertia()
        .component("Erp/Law/Publications/Cadernos")
        .has_count("runs", 1)
        .equals("runs.0.tribunal", "TJSP")
        .equals("runs.0.items_missed", 2);
    app.get("/erp/juridico/publicacoes")
        .acting_as(&w.admin_a)
        .await
        .assert_inertia()
        .equals("can_audit", true);

    // Another firm's administrator sees none of them.
    app.get("/erp/juridico/reconciliacao-cadernos")
        .acting_as(&w.admin_b)
        .await
        .assert_inertia()
        .has_count("runs", 0);

    assert_lawyer_cannot_audit(&app).await?;

    Ok(())
}

/// Lawyers without the audit permission cannot open the reconciliation page.
async fn assert_lawyer_cannot_audit(app: &Application) -> laravel::Result<()> {
    let lawyer = User::query()
        .filter(User::email.eq("autonomo@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("seeded lawyer");
    app.get("/erp/juridico/reconciliacao-cadernos")
        .acting_as(&lawyer)
        .await
        .assert_forbidden();
    app.get("/erp/juridico/publicacoes")
        .acting_as(&lawyer)
        .await
        .assert_inertia()
        .equals("can_audit", false);
    Ok(())
}
