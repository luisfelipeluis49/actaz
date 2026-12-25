use std::sync::OnceLock;

use app::models::{CaseMember, Firm, LegalCase, User};
use app::services::court_filing::credentials::{self, EnrollA1Input, EnrollCloudA3Input, SecretBytes};
use app::services::court_filing::{
    AttachDocumentInput, CreatePackageInput, attach_document, confirm_package, create_package, run_preflight,
};
use app::services::vault::{self, NewDocument};
use laravel::model::create;

use crate::common::certs::{GeneratedPfx, TaxIdExt, TestCertSpec, generate_pfx};
use crate::common::members::{ADMIN_EMAIL, LAWYER_EMAIL, seeded_firm, seeded_user};

mod a1_enrollment_inspect;
mod address_lists;
mod after_second_review;
mod answer_page;
mod court_time;
mod departure_limits;
mod homologation_isolation;
mod last_checks;
mod late_by_current_date;
mod member_cpf_rule;
mod mni_local_tls;
mod mni_transport;
mod pje_filers;
mod pre_launch_guards;
mod pre_launch_reply;
mod pre_launch_review_flow;
mod pre_launch_review_reply;
mod review_hardening;
mod review_round2;
mod review_round3_late;
mod review_round3_locks;
mod review_round3_recovery;
mod review_round4_parser;
mod review_round4_workflow;
mod revocation_and_lifecycle;
mod told_to_the_lawyer;
mod unsaved_answers;
mod vault_and_opt_in;

pub const VALID_PJE_CNJ: &str = "0001234-32.2023.5.02.0001";

pub struct AutoFilingFixture {
    pub firm: Firm,
    pub admin: User,
    pub lawyer: User,
    pub legal_case: LegalCase,
}

pub async fn setup_fixture(sealed: bool) -> laravel::Result<AutoFilingFixture> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    let lawyer = seeded_user(LAWYER_EMAIL).await?;
    let legal_case = create_case_for(&firm, &admin, &lawyer, sealed).await?;
    Ok(AutoFilingFixture {
        firm,
        admin,
        lawyer,
        legal_case,
    })
}

pub async fn create_case_for(firm: &Firm, admin: &User, lawyer: &User, sealed: bool) -> laravel::Result<LegalCase> {
    let mut legal_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        responsible_user_id: Some(lawyer.id),
        instance: Some("first".to_string()),
    })
    .await?;
    let mut text = legal_case.text();
    text.title = if sealed {
        "Reclamação trabalhista sigilosa".to_string()
    } else {
        "Reclamação trabalhista ordinária".to_string()
    };
    text.case_number = Some(VALID_PJE_CNJ.to_string());
    legal_case.write_text(text, sealed).await?;
    if sealed {
        create!(CaseMember {
            firm_id: firm.id,
            legal_case_id: legal_case.id,
            user_id: lawyer.id,
            added_by_id: Some(admin.id),
        })
        .await?;
    }
    Ok(legal_case)
}

pub async fn fixture_with_new_case(fx: &AutoFilingFixture, sealed: bool) -> laravel::Result<AutoFilingFixture> {
    let legal_case = create_case_for(&fx.firm, &fx.admin, &fx.lawyer, sealed).await?;
    Ok(AutoFilingFixture {
        firm: fx.firm.clone(),
        admin: fx.admin.clone(),
        lawyer: fx.lawyer.clone(),
        legal_case,
    })
}

pub fn minimal_pdf() -> Vec<u8> {
    b"%PDF-1.4\n1 0 obj\n<< /Type /Catalog >>\nendobj\ntrailer\n<< /Root 1 0 R >>\n%%EOF\n".to_vec()
}

pub fn minimal_png() -> Vec<u8> {
    vec![
        0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, b'I', b'H', b'D', b'R', 0x00, 0x00,
        0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53, 0xDE,
    ]
}

pub async fn prepare_confirmed_package(
    fx: &AutoFilingFixture,
    actor: &User,
    title: &str,
) -> laravel::Result<app::models::FilingPackage> {
    prepare_confirmed_package_of(fx, actor, title, minimal_pdf()).await
}

pub async fn prepare_confirmed_package_of(
    fx: &AutoFilingFixture,
    actor: &User,
    title: &str,
    petition: Vec<u8>,
) -> laravel::Result<app::models::FilingPackage> {
    let doc = store_petition_pdf(fx, actor, petition).await?;
    let pkg = create_package(
        &fx.legal_case,
        actor,
        CreatePackageInput {
            title: title.to_string(),
            cnj_number: None,
            petition_kind: "manifestacao".to_string(),
            deadline_id: None,
            classe_processual: None,
            assunto_processual: None,
            notes: None,
            double_check_required: false,
        },
    )
    .await?;
    attach_document(
        &pkg,
        &fx.legal_case,
        actor,
        AttachDocumentInput {
            vault_document_id: doc.id,
            role: "petition".to_string(),
            label: None,
        },
    )
    .await?;
    let ready = run_preflight(&pkg, actor).await?;
    confirm_package(&ready, actor, ready.revision, true, None).await
}

async fn store_petition_pdf(
    fx: &AutoFilingFixture,
    actor: &User,
    petition: Vec<u8>,
) -> laravel::Result<app::models::VaultDocument> {
    Box::pin(vault::store_bytes(
        fx.firm.id,
        NewDocument {
            title: "Petição inicial PJe",
            kind: "petition",
            legal_case_id: Some(fx.legal_case.id),
            contact_id: None,
            uploaded_by_id: Some(actor.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: false,
        },
        petition,
    ))
    .await
}

pub async fn enroll_test_cloud_a3(firm_id: i64, user: &User) -> laravel::Result<app::models::FilingCredential> {
    credentials::enroll_cloud_a3(
        firm_id,
        user,
        EnrollCloudA3Input {
            provider: "birdid".to_string(),
            label: "BirdID Dra. Advogada".to_string(),
            subject_cn: "DRA ADVOGADA:12345678900".to_string(),
            oab_masked: Some("SP ***456".to_string()),
            issuer_cn: Some("AC Soluti Multipla v5".to_string()),
            serial_number: Some("ABC123456".to_string()),
            expires_at: None,
            credential_ref: SecretBytes::from_string("birdid-secret-ref-999".to_string()),
            consent_accepted: true,
            consent_version: "2026-12-v1".to_string(),
        },
    )
    .await
}

pub const TEST_A1_PIN: &str = "PinSuperSecreto#2026";

/// A new certificate authority every time, so two of these do not trust each other.
pub fn generate_test_ecpf() -> GeneratedPfx {
    generate_ecpf_of(TEST_A1_CPF)
}

pub fn generate_ecpf_of(cpf: &str) -> GeneratedPfx {
    generate_pfx(TestCertSpec {
        common_name: &format!("DR ADVOGADO A1:{cpf}"),
        tax_id_ext: Some(TaxIdExt::Cpf(cpf)),
        not_before: (2026, 1, 1),
        not_after: (2028, 12, 31),
        is_ca: false,
        digital_signature: true,
        legacy_pbes1: false,
        password: TEST_A1_PIN,
    })
}

pub fn test_ecpf_pfx() -> &'static GeneratedPfx {
    static CACHED: OnceLock<GeneratedPfx> = OnceLock::new();
    CACHED.get_or_init(generate_test_ecpf)
}

pub fn test_ecpf_pfx_bytes() -> &'static [u8] {
    test_ecpf_pfx().pfx_bytes.as_slice()
}

pub const TEST_A1_CPF: &str = "99988877766";

/// Puts a CPF on file without the administrator's form, for tests about something else.
pub async fn put_cpf_on_file(firm_id: i64, user_id: i64, cpf: &str) -> laravel::Result<()> {
    let (sealed, hint) = (laravel::crypt::encrypt_string(cpf)?, &cpf[cpf.len() - 2..]);
    laravel::db::query!(
        "INSERT INTO filing_member_cpfs (firm_id, user_id, cpf, cpf_hint)
         VALUES ({firm_id}, {user_id}, {sealed}, {hint})
         ON CONFLICT (firm_id, user_id) DO UPDATE SET cpf = EXCLUDED.cpf, cpf_hint = EXCLUDED.cpf_hint"
    )
    .insert()
    .await?;
    Ok(())
}

pub async fn enroll_test_a1(firm: &Firm, user: &User) -> laravel::Result<app::models::FilingCredential> {
    put_cpf_on_file(firm.id, user.id, TEST_A1_CPF).await?;
    enroll_a1_file(firm, user, test_ecpf_pfx_bytes().to_vec()).await
}

/// The CPF on file must already be the one of the certificate.
pub async fn enroll_a1_file(
    firm: &Firm,
    user: &User,
    pfx_bytes: Vec<u8>,
) -> laravel::Result<app::models::FilingCredential> {
    credentials::enroll_a1_certificate(
        firm,
        user,
        EnrollA1Input {
            label: "e-CPF A1 Pessoal".to_string(),
            oab_masked: Some("SP ***789".to_string()),
            pfx_bytes: SecretBytes::new(pfx_bytes),
            pin: SecretBytes::from_string(TEST_A1_PIN.to_string()),
            consent_accepted: true,
            consent_version: "2026-12-v1".to_string(),
            confirmed_fingerprint: None,
        },
    )
    .await
}

pub fn multipart_a1_inspect_body(boundary: &str, pfx_bytes: &[u8], pin: &str, filename: &str) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(format!("Content-Disposition: form-data; name=\"pin\"\r\n\r\n{pin}\r\n").as_bytes());
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        format!(
            "Content-Disposition: form-data; name=\"pfx\"; filename=\"{filename}\"\r\nContent-Type: application/x-pkcs12\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(pfx_bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

pub fn multipart_a1_body(
    boundary: &str,
    consent_accepted: &str,
    pfx_bytes: &[u8],
    pin: &str,
    confirmed_fingerprint: Option<&str>,
) -> Vec<u8> {
    let mut body = Vec::new();
    let mut fields = vec![
        ("label", "Meu e-CPF A1"),
        ("oab_masked", "SP ***111"),
        ("pin", pin),
        ("consent_accepted", consent_accepted),
        ("consent_version", "2026-12-v1"),
    ];
    if let Some(fp) = confirmed_fingerprint {
        fields.push(("confirmed_fingerprint", fp));
    }
    for (k, v) in fields {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(format!("Content-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n").as_bytes());
    }
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        b"Content-Disposition: form-data; name=\"pfx\"; filename=\"cert.pfx\"\r\nContent-Type: application/x-pkcs12\r\n\r\n",
    );
    body.extend_from_slice(pfx_bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}
