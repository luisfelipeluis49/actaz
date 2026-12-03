//! Publications inbox (#27): filters, triage (link, dismiss, deadline), permissions and tenant isolation.

use app::models::{Deadline, Firm, FirmUser, LegalCase, Profile, Publication, PublicationDeadline, User};
use app::seeders;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil::date;

const CASE_NUMBER: &str = "1000123-35.2024.8.26.0100";

struct World {
    firm_a: Firm,
    admin_a: User,
    collaborator_a: User,
    case_a: LegalCase,
    matched_a: Publication,
    unmatched_a: Publication,
    admin_b: User,
    case_b: LegalCase,
    publication_b: Publication,
}

async fn world(app: &Application) -> laravel::Result<World> {
    app.seed(seeders::database).await;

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
    let collaborator_a = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("seeded collaborator");
    let case_a = create!(LegalCase::factory() {
        firm_id: firm_a.id,
        title: "Ação de Cobrança A",
        case_number: Some(CASE_NUMBER.to_string()),
    })
    .await?;
    let matched_a = create!(Publication::factory() {
        firm_id: firm_a.id,
        source_id: "900000001",
        case_number: Some(CASE_NUMBER.to_string()),
        availability_date: date(2026, 9, 4),
        raw_text: "<p>Intima&ccedil;&atilde;o sint&eacute;tica A.</p>",
        legal_case_id: Some(case_a.id),
        match_reason: Some("cnj_number".to_string()),
        status: "matched",
    })
    .await?;
    let unmatched_a = create!(Publication::factory() {
        firm_id: firm_a.id,
        source_id: "900000002",
        case_number: Some("0001234-32.2023.5.02.0001".to_string()),
        match_reason: Some("oab".to_string()),
    })
    .await?;

    let firm_b = create!(Firm::factory() {
        name: "Outro Escritório",
        slug: "outro-escritorio",
    })
    .await?;
    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first()
        .await?
        .expect("admin profile");
    let admin_b = create!(User::factory() {
        name: "Admin B",
        email: "admin-b@outro.com.br",
    })
    .await?;
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: admin_b.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;
    let case_b = create!(LegalCase::factory() {
        firm_id: firm_b.id,
        title: "Processo Sigiloso B",
    })
    .await?;
    let publication_b = create!(Publication::factory() {
        firm_id: firm_b.id,
        source_id: "900000009",
        raw_text: "<p>Texto secreto B</p>",
        legal_case_id: Some(case_b.id),
        status: "matched",
    })
    .await?;

    Ok(World {
        firm_a,
        admin_a,
        collaborator_a,
        case_a,
        matched_a,
        unmatched_a,
        admin_b,
        case_b,
        publication_b,
    })
}

fn path(publication: &Publication) -> String {
    format!("/erp/juridico/publicacoes/{}", publication.id)
}

fn deadline_form() -> Vec<(&'static str, String)> {
    vec![
        ("title", "Manifestação".to_string()),
        ("kind", "procedural".to_string()),
        ("length", "15".to_string()),
        ("unit", "business_days".to_string()),
        ("soft_offset_days", "2".to_string()),
    ]
}

#[laravel::test]
async fn guests_are_redirected_to_login(app: Application) -> laravel::Result<()> {
    app.get("/erp/juridico/publicacoes").await.assert_redirect();
    app.post("/erp/juridico/publicacoes/1/descarte").await.assert_redirect();

    Ok(())
}

#[laravel::test]
async fn the_inbox_lists_only_the_firms_publications(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;

    app.get("/erp/juridico/publicacoes")
        .acting_as(&w.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Law/Publications/Index")
        .has_count("publications.data", 2)
        .missing("publications.data.0.raw_text")
        .missing("publications.data.0.raw_payload");

    app.get("/erp/juridico/publicacoes?status=all")
        .acting_as(&w.admin_b)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("publications.data", 1)
        .equals("publications.data.0.id", w.publication_b.id);

    Ok(())
}

#[laravel::test]
async fn each_inbox_filter_selects_its_own_set(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let seen = create!(Publication::factory() {
        firm_id: w.firm_a.id,
        source_id: "900000003",
        seen_at: Some(laravel::now().timestamp()),
    })
    .await?;
    let dismissed = create!(Publication::factory().dismissed() {
        firm_id: w.firm_a.id,
        source_id: "900000004",
    })
    .await?;
    let processed = create!(Publication::factory() {
        firm_id: w.firm_a.id,
        source_id: "900000005",
        legal_case_id: Some(w.case_a.id),
        status: "processed",
    })
    .await?;

    let expectations: [(&str, Vec<i64>); 7] = [
        ("pending", vec![w.matched_a.id, w.unmatched_a.id, seen.id]),
        ("new", vec![w.matched_a.id, w.unmatched_a.id]),
        ("matched", vec![w.matched_a.id]),
        ("unmatched", vec![w.unmatched_a.id, seen.id]),
        ("dismissed", vec![dismissed.id]),
        ("processed", vec![processed.id]),
        (
            "all",
            vec![w.matched_a.id, w.unmatched_a.id, seen.id, dismissed.id, processed.id],
        ),
    ];

    for (filter, mut expected) in expectations {
        expected.sort_unstable();
        app.get(format!("/erp/juridico/publicacoes?status={filter}"))
            .acting_as(&w.admin_a)
            .await
            .assert_ok()
            .assert_inertia()
            .satisfies("publications.data", |rows: Vec<serde_json::Value>| {
                let mut ids: Vec<i64> = rows.iter().filter_map(|r| r["id"].as_i64()).collect();
                ids.sort_unstable();
                ids == expected
            });
    }

    Ok(())
}

#[laravel::test]
async fn the_detail_shows_plain_text_and_marks_the_publication_seen(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;

    app.get(path(&w.matched_a))
        .acting_as(&w.collaborator_a)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Law/Publications/Show")
        .equals("publication.text", "Intimação sintética A.")
        .equals("publication.court_ref", "8.26")
        .equals("linked_case.id", w.case_a.id)
        .missing("publication.raw_text")
        .missing("publication.raw_payload")
        .equals("can_manage", false);

    let reloaded = Publication::find_or_fail(w.matched_a.id).await?;
    assert!(reloaded.seen_at.is_some());

    Ok(())
}

#[laravel::test]
async fn other_firms_publications_are_not_found(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let other = path(&w.publication_b);

    app.get(&other).acting_as(&w.admin_a).await.assert_status(404);
    app.post(format!("{other}/processo"))
        .acting_as(&w.admin_a)
        .form([("legal_case_id", w.case_a.id.to_string())])
        .await
        .assert_status(404);
    app.post(format!("{other}/descarte"))
        .acting_as(&w.admin_a)
        .form([("reason", "teste")])
        .await
        .assert_status(404);
    app.delete(format!("{other}/descarte"))
        .acting_as(&w.admin_a)
        .await
        .assert_status(404);
    app.post(format!("{other}/prazos"))
        .acting_as(&w.admin_a)
        .form(deadline_form())
        .await
        .assert_status(404);

    let untouched = Publication::find_or_fail(w.publication_b.id).await?;
    assert_eq!(untouched.status, "matched");
    assert!(untouched.seen_at.is_none());

    Ok(())
}

#[laravel::test]
async fn linking_to_a_case_marks_it_matched_by_hand(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;

    app.post(format!("{}/processo", path(&w.unmatched_a)))
        .acting_as(&w.admin_a)
        .form([("legal_case_id", w.case_a.id.to_string())])
        .await
        .assert_redirect();

    let linked = Publication::find_or_fail(w.unmatched_a.id).await?;
    assert_eq!(linked.legal_case_id, Some(w.case_a.id));
    assert_eq!(linked.status, "matched");
    assert_eq!(linked.match_reason.as_deref(), Some("manual"));
    assert_eq!(linked.matched_by_user_id, Some(w.admin_a.id));
    app.assert_database_has(
        "activity_log",
        json!({ "action": "publication.linked", "subject_id": linked.id, "user_id": w.admin_a.id }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn another_firms_case_cannot_be_linked(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;

    app.post(format!("{}/processo", path(&w.unmatched_a)))
        .acting_as(&w.admin_a)
        .form([("legal_case_id", w.case_b.id.to_string())])
        .await
        .assert_invalid_messages(&[("legal_case_id", "Selecione um processo do escritório.")]);

    let unchanged = Publication::find_or_fail(w.unmatched_a.id).await?;
    assert_eq!(unchanged.legal_case_id, None);

    Ok(())
}

#[laravel::test]
async fn dismissing_needs_a_reason_and_can_be_undone(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let dismissal = format!("{}/descarte", path(&w.unmatched_a));

    app.post(&dismissal)
        .acting_as(&w.admin_a)
        .form([("reason", "")])
        .await
        .assert_invalid_messages(&[("reason", "Informe o motivo do descarte.")]);

    app.post(&dismissal)
        .acting_as(&w.admin_a)
        .form([("reason", "Processo de outro escritório")])
        .await
        .assert_redirect();
    let dismissed = Publication::find_or_fail(w.unmatched_a.id).await?;
    assert_eq!(dismissed.status, "dismissed");
    assert_eq!(
        dismissed.dismissed_reason.as_deref(),
        Some("Processo de outro escritório")
    );

    app.delete(&dismissal).acting_as(&w.admin_a).await.assert_redirect();
    let restored = Publication::find_or_fail(w.unmatched_a.id).await?;
    assert_eq!(restored.status, "unmatched");
    assert_eq!(restored.dismissed_reason, None);
    app.assert_database_has("activity_log", json!({ "action": "publication.restored" }))
        .await;

    Ok(())
}

#[laravel::test]
async fn a_deadline_from_a_publication_runs_the_engine_from_the_availability_date(
    app: Application,
) -> laravel::Result<()> {
    let w = world(&app).await?;
    // No CNJ number, so no court: the dates rely on the national calendar only, independent of the per-court
    // calendars of #25.
    let case = create!(LegalCase::factory() {
        firm_id: w.firm_a.id,
        title: "Consulta pré-processual",
    })
    .await?;
    let publication = create!(Publication::factory() {
        firm_id: w.firm_a.id,
        source_id: "900000007",
        availability_date: date(2026, 9, 4),
        legal_case_id: Some(case.id),
        match_reason: Some("manual".to_string()),
        status: "matched",
    })
    .await?;
    let mut form = deadline_form();
    form.push(("assignee_id", w.admin_a.id.to_string()));

    app.post(format!("{}/prazos", path(&publication)))
        .acting_as(&w.admin_a)
        .form(form)
        .await
        .assert_redirect();

    // Availability Fri 04/09/2026, Mon 07/09 holiday → publication Tue 08/09 → 15 business days → Tue 29/09/2026
    // (Art. 219, Art. 224 §§2º-3º CPC). Soft target: 2 business days before → Fri 25/09/2026.
    app.assert_database_has(
        "deadlines",
        json!({
            "firm_id": w.firm_a.id,
            "legal_case_id": case.id,
            "title": "Manifestação",
            "trigger_kind": "availability",
            "trigger_date": "2026-09-04",
            "availability_date": "2026-09-04",
            "publication_date": "2026-09-08",
            "fatal_deadline": "2026-09-29",
            "soft_deadline": "2026-09-25",
        }),
    )
    .await;

    let deadline = Deadline::query()
        .filter(Deadline::legal_case_id.eq(case.id))
        .first()
        .await?
        .expect("deadline");
    assert_eq!(deadline.court_ref, None);
    let link = PublicationDeadline::query()
        .filter(PublicationDeadline::publication_id.eq(publication.id))
        .first()
        .await?
        .expect("link");
    assert_eq!(link.deadline_id, deadline.id);
    assert_eq!(link.created_by_id, Some(w.admin_a.id));
    assert_eq!(Publication::find_or_fail(publication.id).await?.status, "processed");
    app.assert_database_has("activity_log", json!({ "action": "deadline.created" }))
        .await;
    app.assert_database_has(
        "activity_log",
        json!({ "action": "publication.deadline_created", "subject_id": publication.id }),
    )
    .await;

    app.get(path(&publication))
        .acting_as(&w.admin_a)
        .await
        .assert_inertia()
        .has_count("deadlines", 1)
        .equals("deadlines.0.id", deadline.id);

    Ok(())
}

#[laravel::test]
async fn deadlines_need_a_linked_active_publication(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;

    app.post(format!("{}/prazos", path(&w.unmatched_a)))
        .acting_as(&w.admin_a)
        .form(deadline_form())
        .await
        .assert_invalid_messages(&[("legal_case_id", "Vincule a publicação a um processo")]);

    let cancelled = create!(Publication::factory() {
        firm_id: w.firm_a.id,
        source_id: "900000006",
        legal_case_id: Some(w.case_a.id),
        status: "matched",
        source_active: false,
        cancelled_on: Some(date(2026, 12, 2)),
    })
    .await?;
    app.post(format!("{}/prazos", path(&cancelled)))
        .acting_as(&w.admin_a)
        .form(deadline_form())
        .await
        .assert_invalid_messages(&[("title", "cancelada na fonte")]);

    app.post(format!("{}/prazos", path(&w.matched_a)))
        .acting_as(&w.admin_a)
        .form([("title", ""), ("kind", "procedural"), ("unit", "business_days")])
        .await
        .assert_invalid_messages(&[
            ("title", "Informe o título do prazo."),
            ("length", "Informe a duração do prazo."),
        ]);

    assert_eq!(Deadline::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn viewers_cannot_triage(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;

    app.post(format!("{}/descarte", path(&w.unmatched_a)))
        .acting_as(&w.collaborator_a)
        .form([("reason", "teste")])
        .await
        .assert_forbidden();
    app.post(format!("{}/processo", path(&w.unmatched_a)))
        .acting_as(&w.collaborator_a)
        .form([("legal_case_id", w.case_a.id.to_string())])
        .await
        .assert_forbidden();
    app.post(format!("{}/prazos", path(&w.matched_a)))
        .acting_as(&w.collaborator_a)
        .form(deadline_form())
        .await
        .assert_forbidden();

    Ok(())
}

#[laravel::test]
async fn the_inbox_works_for_a_firm_without_cases(app: Application) -> laravel::Result<()> {
    app.seed(seeders::database).await;
    let firm = create!(Firm::factory() {
        name: "Escritório Novo",
        slug: "escritorio-novo",
    })
    .await?;
    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first()
        .await?
        .expect("admin profile");
    let admin = create!(User::factory() {
        name: "Admin Novo",
        email: "admin@novo.com.br",
    })
    .await?;
    create!(FirmUser {
        firm_id: firm.id,
        user_id: admin.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;
    // First day: OAB numbers registered, no cases yet, so every publication arrives unmatched.
    let publication = create!(Publication::factory() {
        firm_id: firm.id,
        source_id: "900000010",
        match_reason: Some("oab".to_string()),
    })
    .await?;

    app.get("/erp/juridico/publicacoes")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("publications.data", 1)
        .equals("publications.data.0.id", publication.id);
    app.get(path(&publication)).acting_as(&admin).await.assert_ok();

    Ok(())
}
