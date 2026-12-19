use super::{
    CNJ, CNJ_DIGITS, DESCRIPTION, Fixture, OPPOSING, SUBJECT, TITLE, assert_no_secret, deadline_with_proof, fixture,
    linked_publication, make_strict, seeded_profile, strict_url, views_of, visible,
};
use app::config::filesystems::VAULT_DISK;
use app::models::legal_case::{CaseText, SEALED_TITLE};
use app::models::{ActivityLog, CaseMember, Deadline, FilingProof, FirmUser, LegalCase, Publication, User};
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;

#[laravel::test]
async fn a_partner_off_the_list_gets_404_everywhere_on_a_strict_case(app: Application) -> laravel::Result<()> {
    let mut f = fixture().await?;
    storage::fake(VAULT_DISK)?;
    let (deadline, proof) = deadline_with_proof(&app, &f, &f.partner_in).await?;
    let publication = linked_publication(&app, &f).await?;

    // Before strict secrecy, the partner sees the sealed case through the partner exception (ADR 0014).
    app.get(format!("/erp/juridico/cases/{}", f.sealed.id))
        .acting_as(&f.partner_out)
        .await
        .assert_ok();

    make_strict(&mut f.sealed).await?;

    assert_hidden_from_case_lists(&app, &f).await;
    assert_dossier_pages_404(&app, &f, &deadline, &proof, &publication).await;
    assert_hidden_from_linked_lists(&app, &f).await?;
    assert_helpers_hide_case(&f).await?;
    assert_allow_list_still_sees(&app, &f, &deadline, &proof, &publication).await?;

    Ok(())
}

/// The case list and its search show nothing of the strict case to the partner.
async fn assert_hidden_from_case_lists(app: &Application, f: &Fixture) {
    let index = app.get("/erp/juridico/processos").acting_as(&f.partner_out).await;
    assert_no_secret(&index.text());
    assert!(!index.text().contains(SEALED_TITLE));
    index.assert_ok().assert_inertia().has_count("cases.data", 0);
    app.get(format!("/erp/juridico/processos?q={CNJ_DIGITS}"))
        .acting_as(&f.partner_out)
        .await
        .assert_inertia()
        .has_count("cases.data", 0);
}

/// The deadline list and the publication list show nothing of the strict case to the partner.
async fn assert_hidden_from_linked_lists(app: &Application, f: &Fixture) -> laravel::Result<()> {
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
    Ok(())
}

/// The dossier, the edit form, the deadline page, the proof download and the publication all answer 404.
async fn assert_dossier_pages_404(
    app: &Application,
    f: &Fixture,
    deadline: &Deadline,
    proof: &FilingProof,
    publication: &Publication,
) {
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
}

/// The helpers every other surface uses (agenda, hearings, vault, alerts, reviews) follow it too.
async fn assert_helpers_hide_case(f: &Fixture) -> laravel::Result<()> {
    assert!(!visible(&f.partner_out, f.firm_a.id, f.sealed.id).await?);
    assert!(!LegalCase::can_view(f.partner_out.id, &f.sealed).await?);
    assert!(!LegalCase::can_view_id(f.partner_out.id, f.firm_a.id, Some(f.sealed.id)).await?);
    let linked = Deadline::query()
        .filter(Deadline::legal_case_id.is_in(LegalCase::visible_ids(f.partner_out.id, f.firm_a.id)))
        .exists()
        .await?;
    assert!(!linked);
    Ok(())
}

/// The allow-list still sees everything: the partner on it and the responsible lawyer.
async fn assert_allow_list_still_sees(
    app: &Application,
    f: &Fixture,
    deadline: &Deadline,
    proof: &FilingProof,
    publication: &Publication,
) -> laravel::Result<()> {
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
    let f = fixture().await?;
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
async fn other_firms_never_see_or_toggle_a_strict_case(app: Application) -> laravel::Result<()> {
    let mut f = fixture().await?;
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

    assert_sealed_text_unchanged(&f).await?;
    Ok(())
}

/// The real text stays encrypted throughout.
async fn assert_sealed_text_unchanged(f: &Fixture) -> laravel::Result<()> {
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
async fn sealing_makes_a_case_strict_by_default(_: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let mut case = create!(LegalCase::factory() { firm_id: f.firm_a.id, title: "Outro sigiloso" }).await?;
    case.seal(f.partner_in.id).await?;
    let case = LegalCase::find_or_fail(case.id).await?;
    assert!(case.strict_seal, "a newly sealed case is strict");
    assert!(!visible(&f.partner_out, f.firm_a.id, case.id).await?);
    Ok(())
}

#[laravel::test]
async fn administrators_see_every_strict_case_and_their_views_are_logged(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let mut case = f.sealed.clone();
    make_strict(&mut case).await?;
    // An administrator who is not on the allow-list (owner decision: owners and admins see every case).
    let admin = create!(User::factory() { email: "dono@gammarogoncalves.com.br" }).await?;
    create!(FirmUser {
        firm_id: f.firm_a.id,
        user_id: admin.id,
        profile_id: seeded_profile("Administrator").await?.id,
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
