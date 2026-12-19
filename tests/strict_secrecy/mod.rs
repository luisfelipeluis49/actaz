//! Strict secrecy and the view log of sealed cases (#99, ADR 0017).
//!
//! Lei 8.906/1994 (EOAB), Art. 15 § 3º: "As procurações devem ser outorgadas individualmente aos advogados e
//! indicar a sociedade de que façam parte." CPC Art. 107, I: in a sealed case "apenas o advogado constituído terá
//! acesso aos autos"; Art. 189 § 1º restricts the records to "às partes e aos seus procuradores". So a partner who
//! is not named in the procuração may be walled off: a strict case is visible to its allow-list only, partners
//! included. Every view of a sealed case's own pages is logged, with ids only.

use crate::common::members::{seeded_profile, seeded_user};
use app::models::deadline_workflow::WorkflowStatus;
use app::models::legal_case::ALL_CASES_PERMISSION;
use app::models::{
    Deadline, FilingProof, Firm, FirmUser, LegalCase, Permission, Profile, ProfilePermission, Publication,
    SealedCaseView, User,
};
use laravel::http::client::Attachment;
use laravel::model::{create, update};
use laravel::testing::prelude::*;

mod access;
mod toggle;
mod views;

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

async fn fixture() -> laravel::Result<Fixture> {
    let firm_a = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm");
    let partner_in = seeded_user("admin@gammarogoncalves.com.br").await?;
    let responsible = seeded_user("autonomo@gammarogoncalves.com.br").await?;
    let associate = seeded_user("supervisionado@gammarogoncalves.com.br").await?;

    let partner_out = seed_partner_out(&firm_a).await?;
    let admin_b = seed_firm_b().await?;
    let sealed = seed_sealed_case(&firm_a, &partner_in, &responsible).await?;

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

/// A partner of firm A who is not on the allow-list of the sealed case.
async fn seed_partner_out(firm_a: &Firm) -> laravel::Result<User> {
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
    Ok(partner_out)
}

/// A second firm with its own administrator, who must never see firm A's sealed case.
async fn seed_firm_b() -> laravel::Result<User> {
    let firm_b = create!(Firm::factory() {
        name: "Outro Escritório",
        slug: "outro-escritorio",
    })
    .await?;
    let admin_b = create!(User::factory() { email: "admin-b@outro.com.br" }).await?;
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: admin_b.id,
        profile_id: seeded_profile("Administrator").await?.id,
        active: true,
    })
    .await?;
    Ok(admin_b)
}

/// A sealed case of firm A, sealed by `partner_in`, with strict secrecy off.
async fn seed_sealed_case(firm_a: &Firm, partner_in: &User, responsible: &User) -> laravel::Result<LegalCase> {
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
    Ok(sealed)
}

/// Makes the case strict directly (the HTTP toggle has its own tests).
async fn make_strict(case: &mut LegalCase) -> laravel::Result<()> {
    update!(case { strict_seal: true }).await?;
    Ok(())
}

/// A partner who is not a firm administrator: every Administrator permission except `law.cases.all.view`.
async fn partner_profile() -> laravel::Result<Profile> {
    let admin = seeded_profile("Administrator").await?;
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
