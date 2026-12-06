//! Strict secrecy and the view log of sealed cases (#99, ADR 0017).
//!
//! Lei 8.906/1994 (EOAB), Art. 15 § 3º: "As procurações devem ser outorgadas individualmente aos advogados e
//! indicar a sociedade de que façam parte." CPC Art. 107, I: in a sealed case "apenas o advogado constituído terá
//! acesso aos autos"; Art. 189 § 1º restricts the records to "às partes e aos seus procuradores". So a partner who
//! is not named in the procuração may be walled off: a strict case is visible to its allow-list only, partners
//! included. Every view of a sealed case's own pages is logged, with ids only.

use app::config::filesystems::VAULT_DISK;
use app::models::deadline_workflow::WorkflowStatus;
use app::models::legal_case::{ALL_CASES_PERMISSION, CaseText, SEALED_TITLE};
use app::models::{
    ActivityLog, CaseMember, Deadline, FilingProof, Firm, FirmUser, LegalCase, Permission, Profile, ProfilePermission,
    Publication, SealedCaseView, User,
};
use app::seeders;
use laravel::db;
use laravel::http::client::Attachment;
use laravel::model::{create, update};
use laravel::storage;
use laravel::testing::prelude::*;

const TITLE: &str = "Divórcio litigioso Helena";
const CNJ: &str = "1000123-35.2024.8.26.0100";
const CNJ_DIGITS: &str = "10001233520248260100";
const SUBJECT: &str = "Partilha de bens";
const OPPOSING: &str = "Cônjuge Rodrigo";
const DESCRIPTION: &str = "Pedido de muralha ética pela cliente";
const SECRETS: [&str; 5] = [TITLE, CNJ, SUBJECT, OPPOSING, DESCRIPTION];
const PUBLICATION_TEXT: &str = "Intimação estritamente sigilosa";

struct Fixture {
    firm_a: Firm,
    /// Partner (`law.cases.sealed.manage`) who sealed the case: on the allow-list.
    partner_in: User,
    /// Another partner of the firm (`law.cases.sealed.manage`, not an administrator), not on the allow-list.
    partner_out: User,
    /// Autonomous lawyer, the case's responsible lawyer: on the allow-list, without `law.cases.sealed.manage`.
    responsible: User,
    /// Supervised lawyer: `law.cases.view`, not on the allow-list, not a partner.
    associate: User,
    admin_b: User,
    /// Sealed, not strict.
    sealed: LegalCase,
}

async fn fixture(app: &Application) -> laravel::Result<Fixture> {
    app.seed(seeders::database).await;

    let firm_a = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm");
    let partner_in = user_by_email("admin@gammarogoncalves.com.br").await?;
    let responsible = user_by_email("autonomo@gammarogoncalves.com.br").await?;
    let associate = user_by_email("supervisionado@gammarogoncalves.com.br").await?;

    let partner_out = create!(User::factory() {
        name: "Sócia Fora da Lista",
        email: "socia@gammarogoncalves.com.br",
    })
    .await?;
    create!(FirmUser {
        firm_id: firm_a.id,
        user_id: partner_out.id,
        profile_id: partner_profile().await?.id,
        active: true,
    })
    .await?;

    let firm_b = create!(Firm::factory() {
        name: "Outro Escritório",
        slug: "outro-escritorio",
    })
    .await?;
    let admin_b = create!(User::factory() { email: "admin-b@outro.com.br" }).await?;
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: admin_b.id,
        profile_id: profile("Administrator").await?.id,
        active: true,
    })
    .await?;

    let mut sealed = create!(LegalCase::factory() {
        firm_id: firm_a.id,
        title: TITLE,
        case_number: CNJ,
        subject: SUBJECT,
        opposing_party: OPPOSING,
        description: DESCRIPTION,
        responsible_user_id: Some(responsible.id),
    })
    .await?;
    sealed.seal(partner_in.id).await?;
    // Sealing makes a case strict by default (ADR 0017); this fixture case starts relaxed.
    update!(sealed { strict_seal: false }).await?;

    Ok(Fixture {
        firm_a,
        partner_in,
        partner_out,
        responsible,
        associate,
        admin_b,
        sealed,
    })
}

/// Makes the case strict directly (the HTTP toggle has its own tests).
async fn make_strict(case: &mut LegalCase) -> laravel::Result<()> {
    update!(case { strict_seal: true }).await?;
    Ok(())
}

async fn user_by_email(email: &str) -> laravel::Result<User> {
    Ok(User::query()
        .filter(User::email.eq(email))
        .first()
        .await?
        .expect("seeded user"))
}

/// A partner who is not a firm administrator: every Administrator permission except `law.cases.all.view`.
async fn partner_profile() -> laravel::Result<Profile> {
    let admin = profile("Administrator").await?;
    let partner = create!(Profile::factory() { name: "Partner" }).await?;
    let all_cases = Permission::query()
        .filter(Permission::key.eq(ALL_CASES_PERMISSION))
        .first()
        .await?
        .expect("seeded permission");
    for row in ProfilePermission::query()
        .filter(ProfilePermission::profile_id.eq(admin.id) & ProfilePermission::permission_id.ne(all_cases.id))
        .get()
        .await?
    {
        create!(ProfilePermission {
            profile_id: partner.id,
            permission_id: row.permission_id,
        })
        .await?;
    }
    Ok(partner)
}

async fn profile(name: &str) -> laravel::Result<Profile> {
    Ok(Profile::query()
        .filter(Profile::name.eq(name))
        .first()
        .await?
        .expect("seeded profile"))
}

fn assert_no_secret(body: &str) {
    for secret in SECRETS {
        assert!(!body.contains(secret), "response leaked a sealed value");
    }
    assert!(!body.contains(PUBLICATION_TEXT), "response leaked a sealed publication");
}

fn strict_url(case_id: i64) -> String {
    format!("/erp/juridico/cases/{case_id}/sigilo-estrito")
}

fn pdf() -> Attachment {
    Attachment::from_data(
        b"%PDF-1.4\n1 0 obj << /Type /Catalog >> endobj\ntrailer << /Root 1 0 R >>\n%%EOF\n".to_vec(),
        "recibo.pdf",
    )
}

/// A deadline of the case, filed by `filer` with a proof, so it has a downloadable filing proof.
async fn deadline_with_proof(app: &Application, f: &Fixture, filer: &User) -> laravel::Result<(Deadline, FilingProof)> {
    let deadline = create!(Deadline::factory() {
        firm_id: f.firm_a.id,
        legal_case_id: f.sealed.id,
        assignee_id: Some(filer.id),
        workflow_status: Some(WorkflowStatus::InProgress),
        title: "Contestação",
    })
    .await?;
    app.post(format!("/erp/juridico/prazos/{}/protocolo", deadline.id))
        .acting_as(filer)
        .from(&format!("/erp/juridico/prazos/{}", deadline.id))
        .form([
            ("protocol_number", "PJE-2026-000999".to_string()),
            ("filed_at", "2026-01-10T10:30".to_string()),
        ])
        .attach("proof", pdf())
        .await
        .assert_redirect();
    let proof = FilingProof::latest_for(&deadline).await?.expect("proof");
    Ok((deadline, proof))
}

/// A publication linked to the case (encrypted, since the case is sealed).
async fn linked_publication(app: &Application, f: &Fixture) -> laravel::Result<Publication> {
    let publication = create!(Publication::factory() {
        firm_id: f.firm_a.id,
        raw_text: format!("<p>{PUBLICATION_TEXT}.</p>"),
        case_number: Some(CNJ.to_string()),
    })
    .await?;
    app.post(format!("/erp/juridico/publicacoes/{}/processo", publication.id))
        .acting_as(&f.partner_in)
        .form([("legal_case_id", f.sealed.id.to_string())])
        .await
        .assert_redirect();
    Ok(publication)
}

async fn views_of(case_id: i64) -> laravel::Result<Vec<SealedCaseView>> {
    SealedCaseView::query()
        .filter(SealedCaseView::legal_case_id.eq(case_id))
        .order_by(SealedCaseView::id.asc())
        .get()
        .await
}

async fn visible(user: &User, firm_id: i64, case_id: i64) -> laravel::Result<bool> {
    LegalCase::query()
        .filter(LegalCase::id.eq(case_id) & LegalCase::visible_to(user.id, firm_id))
        .exists()
        .await
}

#[laravel::test]
async fn a_partner_off_the_list_gets_404_everywhere_on_a_strict_case(app: Application) -> laravel::Result<()> {
    let mut f = fixture(&app).await?;
    storage::fake(VAULT_DISK)?;
    let (deadline, proof) = deadline_with_proof(&app, &f, &f.partner_in).await?;
    let publication = linked_publication(&app, &f).await?;

    // Before strict secrecy, the partner sees the sealed case through the partner exception (ADR 0014).
    app.get(format!("/erp/juridico/cases/{}", f.sealed.id))
        .acting_as(&f.partner_out)
        .await
        .assert_ok();

    make_strict(&mut f.sealed).await?;

    // The list and search.
    let index = app.get("/erp/juridico/processos").acting_as(&f.partner_out).await;
    assert_no_secret(&index.text());
    assert!(!index.text().contains(SEALED_TITLE));
    index.assert_ok().assert_inertia().has_count("cases.data", 0);
    app.get(format!("/erp/juridico/processos?q={CNJ_DIGITS}"))
        .acting_as(&f.partner_out)
        .await
        .assert_inertia()
        .has_count("cases.data", 0);

    // The dossier, the edit form, the deadline page, the proof download and the publication.
    for path in [
        format!("/erp/juridico/cases/{}", f.sealed.id),
        format!("/erp/juridico/cases/{}/editar", f.sealed.id),
        format!("/erp/juridico/prazos/{}", deadline.id),
        format!("/erp/juridico/prazos/{}/comprovantes/{}", deadline.id, proof.id),
        format!("/erp/juridico/publicacoes/{}", publication.id),
    ] {
        let response = app.get(&path).acting_as(&f.partner_out).await;
        assert_no_secret(&response.text());
        response.assert_not_found();
    }

    // Lists of linked records: deadlines and publications.
    let deadlines = app.get("/erp/juridico/prazos").acting_as(&f.partner_out).await;
    assert!(!deadlines.text().contains("Contestação"));
    deadlines
        .assert_ok()
        .assert_inertia()
        .has_count("deadlines", 0)
        .has_count("cases", 0);
    let publications = app
        .get("/erp/juridico/publicacoes?status=all")
        .acting_as(&f.partner_out)
        .await;
    assert_no_secret(&publications.text());
    publications
        .assert_ok()
        .assert_inertia()
        .has_count("publications.data", 0);

    // The helpers every other surface uses (agenda, hearings, vault, alerts, reviews) follow it too.
    assert!(!visible(&f.partner_out, f.firm_a.id, f.sealed.id).await?);
    assert!(!LegalCase::can_view(f.partner_out.id, &f.sealed).await?);
    assert!(!LegalCase::can_view_id(f.partner_out.id, f.firm_a.id, Some(f.sealed.id)).await?);
    let linked = Deadline::query()
        .filter(Deadline::legal_case_id.is_in(LegalCase::visible_ids(f.partner_out.id, f.firm_a.id)))
        .exists()
        .await?;
    assert!(!linked);

    // The allow-list still sees everything: the partner on it and the responsible lawyer.
    for member in [&f.partner_in, &f.responsible] {
        app.get(format!("/erp/juridico/cases/{}", f.sealed.id))
            .acting_as(member)
            .await
            .assert_ok();
        app.get(format!("/erp/juridico/prazos/{}", deadline.id))
            .acting_as(member)
            .await
            .assert_ok();
    }
    app.get(format!(
        "/erp/juridico/prazos/{}/comprovantes/{}",
        deadline.id, proof.id
    ))
    .acting_as(&f.partner_in)
    .await
    .assert_ok();
    app.get(format!("/erp/juridico/publicacoes/{}", publication.id))
        .acting_as(&f.partner_in)
        .await
        .assert_ok();
    app.get("/erp/juridico/publicacoes?status=all")
        .acting_as(&f.partner_in)
        .await
        .assert_inertia()
        .has_count("publications.data", 1)
        .equals("publications.data.0.id", publication.id);

    Ok(())
}

#[laravel::test]
async fn partners_still_see_sealed_cases_that_are_not_strict(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let mut strict = create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        title: "Outro processo sigiloso",
    })
    .await?;
    strict.seal(f.partner_in.id).await?;
    make_strict(&mut strict).await?;

    assert!(!CaseMember::is_member(f.sealed.id, f.partner_out.id).await?);
    app.get(format!("/erp/juridico/cases/{}", f.sealed.id))
        .acting_as(&f.partner_out)
        .await
        .assert_ok();
    app.get("/erp/juridico/processos")
        .acting_as(&f.partner_out)
        .await
        .assert_inertia()
        .has_count("cases.data", 1)
        .equals("cases.data.0.title", TITLE);
    assert!(LegalCase::can_view(f.partner_out.id, &f.sealed).await?);
    assert!(!LegalCase::can_view(f.partner_out.id, &strict).await?);

    // Strict secrecy never extends visibility: an associate with `law.cases.view` still sees neither.
    assert!(!visible(&f.associate, f.firm_a.id, f.sealed.id).await?);
    assert!(!visible(&f.associate, f.firm_a.id, strict.id).await?);

    Ok(())
}

#[laravel::test]
async fn only_someone_on_the_allow_list_may_turn_strict_secrecy_on(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;

    // A partner who sees the case only through the partner exception can't lock it (nor lock others out).
    app.get(format!("/erp/juridico/cases/{}", f.sealed.id))
        .acting_as(&f.partner_out)
        .await
        .assert_inertia()
        .equals("confidentiality.strict_seal", false)
        .equals("confidentiality.can_manage_strict", false)
        .equals("confidentiality.strict_needs_membership", true);
    app.put(strict_url(f.sealed.id))
        .acting_as(&f.partner_out)
        .form([("strict", "1")])
        .await
        .assert_forbidden();
    assert!(!LegalCase::find_or_fail(f.sealed.id).await?.strict_seal);

    // Someone who can't see the case gets 404, as for any sealed case.
    let response = app
        .put(strict_url(f.sealed.id))
        .acting_as(&f.associate)
        .form([("strict", "1")])
        .await;
    assert_no_secret(&response.text());
    response.assert_not_found();
    assert!(!LegalCase::find_or_fail(f.sealed.id).await?.strict_seal);

    // The responsible lawyer on the list may turn it on, without `law.cases.sealed.manage`.
    app.get(format!("/erp/juridico/cases/{}", f.sealed.id))
        .acting_as(&f.responsible)
        .await
        .assert_inertia()
        .equals("confidentiality.can_manage_strict", true);
    app.put(strict_url(f.sealed.id))
        .acting_as(&f.responsible)
        .form([("strict", "1")])
        .await
        .assert_redirect();
    assert!(LegalCase::find_or_fail(f.sealed.id).await?.strict_seal);
    app.assert_database_has(
        "activity_log",
        json!({
            "action": "legal_case.strict_seal_enabled",
            "subject_id": f.sealed.id,
            "user_id": f.responsible.id,
            "metadata": {},
        }),
    )
    .await;

    // The partner off the list now gets 404 on the toggle too; the partner on it turns it off.
    app.put(strict_url(f.sealed.id))
        .acting_as(&f.partner_out)
        .form([("strict", "0")])
        .await
        .assert_not_found();
    app.put(strict_url(f.sealed.id))
        .acting_as(&f.partner_in)
        .form([("strict", "0")])
        .await
        .assert_redirect();
    assert!(!LegalCase::find_or_fail(f.sealed.id).await?.strict_seal);
    app.assert_database_has(
        "activity_log",
        json!({
            "action": "legal_case.strict_seal_disabled",
            "subject_id": f.sealed.id,
            "user_id": f.partner_in.id,
            "metadata": {},
        }),
    )
    .await;

    // Exactly what the panel sends: `router.put(url, { strict })` posts JSON with a real boolean.
    for strict in [true, false] {
        app.put(strict_url(f.sealed.id))
            .acting_as(&f.partner_in)
            .json(json!({ "strict": strict }))
            .await
            .assert_redirect();
        assert_eq!(LegalCase::find_or_fail(f.sealed.id).await?.strict_seal, strict);
    }

    // An unsealed case has no strict setting.
    let plain = create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        title: "Processo comum",
    })
    .await?;
    app.put(strict_url(plain.id))
        .acting_as(&f.partner_in)
        .form([("strict", "1")])
        .await
        .assert_not_found();
    assert!(!LegalCase::find_or_fail(plain.id).await?.strict_seal);

    Ok(())
}

#[laravel::test]
async fn unsealing_turns_strict_secrecy_off_and_logs_it(app: Application) -> laravel::Result<()> {
    let mut f = fixture(&app).await?;
    make_strict(&mut f.sealed).await?;

    // Unsealing goes through lifting the secrecy and confirming the release (#105, #81 F6).
    app.post(format!("/erp/juridico/cases/{}/levantamento-sigilo", f.sealed.id))
        .acting_as(&f.partner_in)
        .form([
            ("lifted_on", "2026-11-30"),
            ("decision", "Decisão que levantou o sigilo"),
        ])
        .await
        .assert_redirect();
    app::services::sod::relax_rule(
        f.firm_a.id,
        f.partner_in.id,
        app::services::sod::SodRule::SecrecyLiftDecide,
        "Flexibilização para teste de sigilo estrito.",
    )
    .await?;
    app.post(format!("/erp/juridico/cases/{}/liberacao", f.sealed.id))
        .acting_as(&f.partner_in)
        .form([("confirm", "1")])
        .await
        .assert_redirect();

    let case = LegalCase::find_or_fail(f.sealed.id).await?;
    assert!(!case.is_sealed);
    assert!(!case.strict_seal);
    app.assert_database_has(
        "activity_log",
        json!({ "action": "legal_case.strict_seal_disabled", "subject_id": case.id, "metadata": {} }),
    )
    .await;
    // The database refuses a strict flag on an unsealed case.
    let id = case.id;
    let refused = db::query!("UPDATE legal_cases SET strict_seal = true WHERE id = {id}")
        .statement()
        .await;
    assert!(refused.is_err(), "CHECK (NOT strict_seal OR is_sealed)");

    // Sealing again starts strict, as every newly sealed case (ADR 0017).
    let mut case = case;
    case.seal(f.partner_in.id).await?;
    assert!(LegalCase::find_or_fail(case.id).await?.strict_seal);

    Ok(())
}

#[laravel::test]
async fn opening_a_sealed_dossier_logs_one_view_with_ids_only(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;

    app.get(format!("/erp/juridico/cases/{}", f.sealed.id))
        .acting_as(&f.partner_out)
        .await
        .assert_ok();

    let views = views_of(f.sealed.id).await?;
    assert_eq!(views.len(), 1, "one insert per page view");
    assert_eq!(views[0].firm_id, f.firm_a.id);
    assert_eq!(views[0].user_id, Some(f.partner_out.id));
    assert_eq!(views[0].surface, "dossier");

    // The raw row holds ids, the surface and a timestamp: no case text.
    let id = views[0].id;
    let raw: Option<String> = db::query!("SELECT row_to_json(v)::text FROM sealed_case_views v WHERE id = {id}")
        .scalar()
        .await?;
    let raw = raw.expect("view row");
    assert_no_secret(&raw);
    assert!(!raw.contains(SEALED_TITLE));

    // The panel shows the log to whoever sees the case.
    app.get(format!("/erp/juridico/cases/{}", f.sealed.id))
        .acting_as(&f.responsible)
        .await
        .assert_inertia()
        .has_count("confidentiality.views", 2)
        .equals("confidentiality.views.0.surface", "dossier")
        .equals("confidentiality.views.1.user_name", f.partner_out.name.clone());

    // Append-only: the database refuses updates and deletes.
    let updated = db::query!("UPDATE sealed_case_views SET surface = 'x' WHERE id = {id}")
        .statement()
        .await;
    assert!(updated.is_err());
    let deleted = db::query!("DELETE FROM sealed_case_views WHERE id = {id}")
        .statement()
        .await;
    assert!(deleted.is_err());
    assert_eq!(views_of(f.sealed.id).await?.len(), 2);

    // Refused views are not logged, and an unsealed case's dossier logs nothing.
    app.get(format!("/erp/juridico/cases/{}", f.sealed.id))
        .acting_as(&f.associate)
        .await
        .assert_not_found();
    let plain = create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        title: "Processo comum",
    })
    .await?;
    app.get(format!("/erp/juridico/cases/{}", plain.id))
        .acting_as(&f.partner_in)
        .await
        .assert_ok();
    assert!(views_of(plain.id).await?.is_empty());
    assert_eq!(views_of(f.sealed.id).await?.len(), 2);
    let total = SealedCaseView::query().count().await?;
    assert_eq!(total, 2);

    Ok(())
}

#[laravel::test]
async fn the_deadline_proof_and_publication_pages_log_their_surface(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    storage::fake(VAULT_DISK)?;
    let (deadline, proof) = deadline_with_proof(&app, &f, &f.partner_in).await?;
    let publication = linked_publication(&app, &f).await?;
    let before = views_of(f.sealed.id).await?.len();

    for path in [
        format!("/erp/juridico/prazos/{}", deadline.id),
        format!("/erp/juridico/prazos/{}/comprovantes/{}", deadline.id, proof.id),
        format!("/erp/juridico/publicacoes/{}", publication.id),
        format!("/erp/juridico/cases/{}/editar", f.sealed.id),
    ] {
        app.get(path).acting_as(&f.responsible).await.assert_ok();
    }

    let surfaces: Vec<String> = views_of(f.sealed.id)
        .await?
        .into_iter()
        .skip(before)
        .map(|v| v.surface)
        .collect();
    assert_eq!(surfaces, ["deadline", "filing_proof", "publication", "case_edit"]);

    Ok(())
}

#[laravel::test]
async fn other_firms_never_see_or_toggle_a_strict_case(app: Application) -> laravel::Result<()> {
    let mut f = fixture(&app).await?;
    make_strict(&mut f.sealed).await?;
    // Even a stray allow-list row for another firm's user does not open the case to them.
    CaseMember::add(f.firm_a.id, f.sealed.id, f.admin_b.id, None).await?;

    let response = app
        .get(format!("/erp/juridico/cases/{}", f.sealed.id))
        .acting_as(&f.admin_b)
        .await;
    assert_no_secret(&response.text());
    response.assert_not_found();
    app.put(strict_url(f.sealed.id))
        .acting_as(&f.admin_b)
        .form([("strict", "0")])
        .await
        .assert_not_found();
    assert!(LegalCase::find_or_fail(f.sealed.id).await?.strict_seal);
    app.get("/erp/juridico/processos")
        .acting_as(&f.admin_b)
        .await
        .assert_inertia()
        .has_count("cases.data", 0);

    assert!(views_of(f.sealed.id).await?.is_empty());
    let logs = ActivityLog::query()
        .filter(ActivityLog::action.eq("legal_case.strict_seal_disabled"))
        .count()
        .await?;
    assert_eq!(logs, 0);

    // The real text stays encrypted throughout.
    assert_eq!(
        LegalCase::find_or_fail(f.sealed.id).await?.text(),
        CaseText {
            title: TITLE.into(),
            case_number: Some(CNJ.into()),
            subject: Some(SUBJECT.into()),
            opposing_party: Some(OPPOSING.into()),
            description: Some(DESCRIPTION.into()),
        }
    );

    Ok(())
}

#[laravel::test]
async fn sealing_makes_a_case_strict_by_default(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let mut case = create!(LegalCase::factory() { firm_id: f.firm_a.id, title: "Outro sigiloso" }).await?;
    case.seal(f.partner_in.id).await?;
    let case = LegalCase::find_or_fail(case.id).await?;
    assert!(case.strict_seal, "a newly sealed case is strict");
    assert!(!visible(&f.partner_out, f.firm_a.id, case.id).await?);
    Ok(())
}

#[laravel::test]
async fn administrators_see_every_strict_case_and_their_views_are_logged(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let mut case = f.sealed.clone();
    make_strict(&mut case).await?;
    // An administrator who is not on the allow-list (owner decision: owners and admins see every case).
    let admin = create!(User::factory() { email: "dono@gammarogoncalves.com.br" }).await?;
    create!(FirmUser {
        firm_id: f.firm_a.id,
        user_id: admin.id,
        profile_id: profile("Administrator").await?.id,
        active: true,
    })
    .await?;
    assert!(!CaseMember::is_member(case.id, admin.id).await?);
    assert!(visible(&admin, f.firm_a.id, case.id).await?);

    app.get(format!("/erp/juridico/cases/{}", case.id))
        .acting_as(&admin)
        .await
        .assert_ok();
    assert!(views_of(case.id).await?.iter().any(|v| v.user_id == Some(admin.id)));

    // ...and may relax strict secrecy to recover a case nobody on its list can manage.
    app.put(strict_url(case.id))
        .acting_as(&admin)
        .form([("strict", "0")])
        .await
        .assert_redirect();
    assert!(!LegalCase::find_or_fail(case.id).await?.strict_seal);

    // The non-admin partner still can't see strict cases.
    let mut other = create!(LegalCase::factory() { firm_id: f.firm_a.id, title: "Mais um" }).await?;
    other.seal(f.partner_in.id).await?;
    assert!(!visible(&f.partner_out, f.firm_a.id, other.id).await?);
    Ok(())
}
