//! Import pipeline (#27): matching, LGPD minimisation, idempotency, revisions, cancellations and audit rows.
//! Uses the fake source with anonymised fixtures (`tests/fixtures/djen`); no HTTP at all.

use app::models::{
    ActivityLog, Firm, FirmUser, LegalCase, MemberOabRegistration, Profile, Publication, PublicationImportRun,
    PublicationRevision, User,
};
use app::services::publications::import::{ImportPlan, import_for_firm};
use app::services::publications::{FakePublicationSource, SourceQuery};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::civil::date;
use serde_json::Value;

const PAGE: &str = include_str!("fixtures/djen/comunicacao.json");
const CANCELLED: &str = include_str!("fixtures/djen/cancelled_item.json");

/// The fixture's firm case (synthetic, valid check digits) and the firm lawyer's OAB pair.
const CASE_NUMBER: &str = "1000123-35.2024.8.26.0100";

struct World {
    firm_a: Firm,
    admin_a: User,
    case_a: LegalCase,
    firm_b: Firm,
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

    let firm_b = create!(Firm::factory() {
        name: "Outro Escritório",
        slug: "outro-escritorio",
    })
    .await?;

    Ok(World {
        firm_a,
        admin_a,
        case_a,
        firm_b,
    })
}

fn items() -> Vec<Value> {
    let page: Value = serde_json::from_str(PAGE).expect("fixture");
    page["items"].as_array().cloned().expect("items")
}

fn plan(include_case_queries: bool) -> ImportPlan {
    ImportPlan {
        from: date(2026, 11, 26),
        to: date(2026, 12, 1),
        case_from: include_case_queries.then(|| date(2026, 11, 23)),
    }
}

async fn publication(firm_id: i64, source_id: &str) -> laravel::Result<Option<Publication>> {
    Publication::query()
        .filter(Publication::firm_id.eq(firm_id) & Publication::source_id.eq(source_id))
        .first()
        .await
}

#[laravel::test]
async fn matches_by_cnj_number_first_then_by_oab_pair(_: Application) -> laravel::Result<()> {
    let w = world().await?;
    let source = FakePublicationSource::new(items());

    let summary = import_for_firm(&source, w.firm_a.id, &plan(true)).await?;
    assert_eq!(summary.items_new, 2);

    let matched = publication(w.firm_a.id, "900000001").await?.expect("matched by CNJ");
    assert_eq!(matched.legal_case_id, Some(w.case_a.id));
    assert_eq!(matched.match_reason.as_deref(), Some("cnj_number"));
    assert_eq!(matched.status, "matched");
    assert_eq!(matched.case_number.as_deref(), Some(CASE_NUMBER));
    assert_eq!(matched.suggested_user_id, Some(w.admin_a.id));
    assert!(matched.raw_text.contains("Intima"), "raw text kept verbatim");
    assert_eq!(matched.raw_payload["id"], 900000001);

    let unmatched = publication(w.firm_a.id, "900000002").await?.expect("matched by OAB");
    assert_eq!(unmatched.legal_case_id, None);
    assert_eq!(unmatched.match_reason.as_deref(), Some("oab"));
    assert_eq!(unmatched.status, "unmatched");
    assert_eq!(unmatched.suggested_user_id, Some(w.admin_a.id));

    Ok(())
}

/// Available Thu 08/07/2027. Fri 09/07 is a holiday of the state of São Paulo, so the TJSP publishes on Mon 12/07 and the
/// STJ on Friday, also in a case with a number of the TJSP (#519).
#[laravel::test]
async fn an_act_of_the_stj_is_published_by_the_calendar_of_the_stj(_: Application) -> laravel::Result<()> {
    let w = world().await?;
    let act = |id: i64, tribunal: &str| {
        let mut item = items()[0].clone();
        item["id"] = id.into();
        item["siglaTribunal"] = tribunal.into();
        item["data_disponibilizacao"] = "2027-07-08".into();
        item
    };
    let source = FakePublicationSource::new(vec![act(900_000_091, "TJSP"), act(900_000_092, "STJ")]);
    let days = ImportPlan {
        from: date(2027, 7, 5),
        to: date(2027, 7, 8),
        case_from: None,
    };
    import_for_firm(&source, w.firm_a.id, &days).await?;
    for (id, published) in [("900000091", date(2027, 7, 12)), ("900000092", date(2027, 7, 9))] {
        let stored = publication(w.firm_a.id, id).await?.expect("stored");
        assert_eq!(stored.publication_date, Some(published), "{id}");
    }
    Ok(())
}

#[laravel::test]
async fn publication_date_is_the_first_business_day_after_availability(_: Application) -> laravel::Result<()> {
    let w = world().await?;
    let source = FakePublicationSource::new(items());

    import_for_firm(&source, w.firm_a.id, &plan(false)).await?;

    // CPC Art. 224 §2º / Lei 11.419/2006 Art. 4º §3º: available Tue 01/12/2026 → published Wed 02/12/2026.
    let matched = publication(w.firm_a.id, "900000001").await?.expect("stored");
    assert_eq!(matched.availability_date, date(2026, 12, 1));
    assert_eq!(matched.publication_date, Some(date(2026, 12, 2)));
    assert_eq!(
        matched.publication_rule_version.as_deref(),
        Some(app::support::deadlines::RULE_VERSION)
    );

    Ok(())
}

#[laravel::test]
async fn items_matching_nothing_leave_no_trace(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let source = FakePublicationSource::new(items());

    import_for_firm(&source, w.firm_a.id, &plan(true)).await?;
    // Item 900000003 names only a third party's lawyer and an unknown case (LGPD Art. 6º III).
    app.assert_database_missing("publications", json!({ "source_id": "900000003" }))
        .await;
    assert_eq!(PublicationRevision::query().count().await?, 0);

    let runs = PublicationImportRun::query()
        .filter(PublicationImportRun::firm_id.eq(w.firm_a.id))
        .get()
        .await?;
    for run in &runs {
        assert!(!run.query_key.contains("999001"), "the OAB number is redacted");
        assert!(!run.query_key.contains("1000123"), "the CNJ number is redacted");
    }

    let logs = ActivityLog::query()
        .filter(ActivityLog::firm_id.eq(w.firm_a.id) & ActivityLog::action.eq("publication.imported"))
        .get()
        .await?;
    assert_eq!(logs.len(), 2);
    for log in logs {
        let metadata = log.metadata.to_string();
        assert!(!metadata.contains("Intima"), "publication text is never logged");
        assert!(!metadata.contains("EXEMPLO"), "names are never logged");
    }

    Ok(())
}

#[laravel::test]
async fn re_imports_are_idempotent(_: Application) -> laravel::Result<()> {
    let w = world().await?;
    let source = FakePublicationSource::new(items());

    import_for_firm(&source, w.firm_a.id, &plan(true)).await?;
    let first = publication(w.firm_a.id, "900000001").await?.expect("stored");

    let mut touched = items();
    touched[0]["destinatarioadvogados"][0]["updated_at"] = json!("2026-12-02T08:00:00");
    source.set_items(touched);
    let summary = import_for_firm(&source, w.firm_a.id, &plan(true)).await?;

    assert_eq!(summary.items_new, 0);
    assert_eq!(summary.items_changed, 0);
    assert_eq!(
        Publication::query()
            .filter(Publication::firm_id.eq(w.firm_a.id))
            .count()
            .await?,
        2
    );
    assert_eq!(PublicationRevision::query().count().await?, 0);
    let again = publication(w.firm_a.id, "900000001").await?.expect("stored");
    assert_eq!(again.id, first.id);
    assert!(again.last_seen_at >= first.last_seen_at);

    Ok(())
}

#[laravel::test]
async fn a_cancellation_is_detected_and_the_previous_text_kept_as_a_revision(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let source = FakePublicationSource::new(items());
    import_for_firm(&source, w.firm_a.id, &plan(false)).await?;
    let before = publication(w.firm_a.id, "900000001").await?.expect("stored");

    // DJEN spec (DELETE): once available, "o conteúdo será substituído pelo motivo de cancelamento".
    let mut updated = items();
    updated[0] = serde_json::from_str(CANCELLED).expect("fixture");
    source.set_items(updated);
    let summary = import_for_firm(&source, w.firm_a.id, &plan(false)).await?;

    assert_eq!(summary.items_changed, 1);
    assert_eq!(summary.items_cancelled, 1);
    let after = publication(w.firm_a.id, "900000001").await?.expect("stored");
    assert_eq!(after.id, before.id);
    assert!(!after.source_active);
    assert_eq!(after.cancelled_on, Some(date(2026, 12, 2)));
    assert_eq!(after.cancellation_reason.as_deref(), Some("Publicado por engano"));
    assert_eq!(after.legal_case_id, Some(w.case_a.id), "the link survives");

    let revisions = PublicationRevision::query()
        .filter(PublicationRevision::publication_id.eq(after.id))
        .get()
        .await?;
    assert_eq!(revisions.len(), 1);
    assert_eq!(revisions[0].content_sha256, before.content_sha256);
    assert_eq!(revisions[0].raw_payload["texto"], before.raw_payload["texto"]);

    app.assert_database_has(
        "activity_log",
        json!({ "action": "publication.cancelled", "subject_id": after.id }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn each_firm_keeps_its_own_copy(_: Application) -> laravel::Result<()> {
    let w = world().await?;
    let case_b = create!(LegalCase::factory() {
        firm_id: w.firm_b.id,
        title: "Processo B",
        case_number: Some(CASE_NUMBER.to_string()),
    })
    .await?;
    let source = FakePublicationSource::new(items());

    import_for_firm(&source, w.firm_a.id, &plan(true)).await?;
    import_for_firm(&source, w.firm_b.id, &plan(true)).await?;

    let copy_a = publication(w.firm_a.id, "900000001").await?.expect("firm A copy");
    let copy_b = publication(w.firm_b.id, "900000001").await?.expect("firm B copy");
    assert_ne!(copy_a.id, copy_b.id);
    assert_eq!(copy_a.legal_case_id, Some(w.case_a.id));
    assert_eq!(copy_b.legal_case_id, Some(case_b.id));
    // Firm B has no OAB registration, so the OAB-only item is not kept for it.
    assert!(publication(w.firm_b.id, "900000002").await?.is_none());

    Ok(())
}

/// A publication whose case was deleted has no link, but may still hold what its client could read.
#[laravel::test]
async fn a_late_match_brings_no_summary_of_a_former_case(_: Application) -> laravel::Result<()> {
    let w = world().await?;
    let source = FakePublicationSource::new(items());
    import_for_firm(&source, w.firm_a.id, &plan(false)).await?;
    let mut left_over = publication(w.firm_a.id, "900000002").await?.expect("stored");
    update!(left_over {
        portal_visible: true,
        portal_summary_encrypted: Some("Resumo para outra cliente.".to_string()),
        portal_summary_approved_by_id: Some(w.admin_a.id),
    })
    .await?;
    create!(LegalCase::factory() {
        firm_id: w.firm_a.id,
        title: "Reclamação trabalhista",
        case_number: Some("0001234-32.2023.5.02.0001".to_string()),
    })
    .await?;
    import_for_firm(&source, w.firm_a.id, &plan(false)).await?;

    let linked = publication(w.firm_a.id, "900000002").await?.expect("stored");
    assert!(linked.legal_case_id.is_some());
    assert!(!linked.portal_visible && linked.portal_summary_encrypted.is_none());
    assert!(linked.portal_summary_approved_by_id.is_none());
    Ok(())
}

#[laravel::test]
async fn an_unmatched_publication_is_linked_once_its_case_is_registered(_: Application) -> laravel::Result<()> {
    let w = world().await?;
    let source = FakePublicationSource::new(items());
    import_for_firm(&source, w.firm_a.id, &plan(false)).await?;

    let late_case = create!(LegalCase::factory() {
        firm_id: w.firm_a.id,
        title: "Reclamação trabalhista",
        case_number: Some("0001234-32.2023.5.02.0001".to_string()),
    })
    .await?;
    import_for_firm(&source, w.firm_a.id, &plan(false)).await?;

    let linked = publication(w.firm_a.id, "900000002").await?.expect("stored");
    assert_eq!(linked.legal_case_id, Some(late_case.id));
    assert_eq!(linked.status, "matched");
    assert_eq!(linked.match_reason.as_deref(), Some("cnj_number"));

    Ok(())
}

async fn seed_former_member_with_oab(firm_id: i64) -> laravel::Result<()> {
    let profile = Profile::query()
        .filter(Profile::name.eq("AutonomousLawyer"))
        .first()
        .await?
        .expect("profile");
    let former = create!(User::factory() { name: "Ex-membro" }).await?;
    create!(FirmUser {
        firm_id: firm_id,
        user_id: former.id,
        profile_id: profile.id,
        active: false,
    })
    .await?;
    create!(MemberOabRegistration::factory() {
        firm_id: firm_id,
        user_id: former.id,
        number: "999555",
        state: "MG",
    })
    .await?;
    Ok(())
}

#[laravel::test]
async fn queries_use_active_members_pairs_and_case_numbers_only_when_planned(_: Application) -> laravel::Result<()> {
    let w = world().await?;
    seed_former_member_with_oab(w.firm_a.id).await?;
    let source = FakePublicationSource::new(items());

    import_for_firm(&source, w.firm_a.id, &plan(false)).await?;
    assert_eq!(
        source.queries(),
        vec![SourceQuery::ByOab {
            number: "999001".into(),
            state: "SP".into(),
            from: date(2026, 11, 26),
            to: date(2026, 12, 1),
        }]
    );

    import_for_firm(&source, w.firm_a.id, &plan(true)).await?;
    assert!(source.queries().contains(&SourceQuery::ByCaseNumber {
        digits: "10001233520248260100".into(),
        from: date(2026, 11, 23),
        to: date(2026, 12, 1),
    }));

    Ok(())
}

#[laravel::test]
async fn every_query_writes_an_audit_row_even_when_it_fails(_: Application) -> laravel::Result<()> {
    let w = world().await?;
    let source = FakePublicationSource::new(items());

    import_for_firm(&source, w.firm_a.id, &plan(false)).await?;
    source.fail();
    let summary = import_for_firm(&source, w.firm_a.id, &plan(false)).await?;
    assert_eq!(summary.failed_queries, 1);

    let runs = PublicationImportRun::query()
        .filter(PublicationImportRun::firm_id.eq(w.firm_a.id))
        .order_by(PublicationImportRun::id.asc())
        .get()
        .await?;
    assert_eq!(runs.len(), 2);

    assert_eq!(runs[0].source, "fake");
    assert_eq!(runs[0].query_kind, "oab");
    assert_eq!(runs[0].query_key, "SP/…01");
    assert_eq!(runs[0].http_status, Some(200));
    assert_eq!(runs[0].items_seen, 2);
    assert_eq!(runs[0].items_kept, 2);
    assert_eq!(runs[0].items_new, 2);
    assert!(runs[0].error.is_none());
    assert!(runs[0].finished_at.is_some());

    assert_eq!(runs[1].http_status, Some(503));
    assert_eq!(runs[1].items_seen, 0);
    let error = runs[1].error.as_deref().expect("error stored");
    assert!(error.contains("HTTP 503"));
    assert!(!error.contains("999001"));

    Ok(())
}
