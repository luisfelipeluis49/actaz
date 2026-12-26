use app::models::{Deadline, Firm, LegalCase, User, VaultDocument};
use app::services::vault::{self, NewDocument};
use laravel::model::create;
use laravel::time::civil::date;

use crate::common::members::{ADMIN_EMAIL, seeded_firm, seeded_user};

mod fake_filer;
mod lifecycle;
mod security_and_sod;
mod unreadable;

pub const VALID_TJSP_CNJ: &str = "1000123-35.2024.8.26.0100";
pub const VALID_TRT2_CNJ: &str = "0001234-32.2023.5.02.0001";

pub struct FilingFixture {
    pub firm: Firm,
    pub admin: User,
    pub legal_case: LegalCase,
}

pub async fn setup_fixture(cnj: &str, sealed: bool) -> laravel::Result<FilingFixture> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    let mut legal_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        responsible_user_id: Some(admin.id),
    })
    .await?;
    let mut text = legal_case.text();
    text.title = if sealed {
        "Ação sigilosa de alimentos".to_string()
    } else {
        "Ação ordinária cível".to_string()
    };
    text.case_number = Some(cnj.to_string());
    legal_case.write_text(text, sealed).await?;
    Ok(FilingFixture {
        firm,
        admin,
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

pub async fn store_vault_file(
    firm_id: i64,
    case_id: i64,
    uploader_id: i64,
    title: &str,
    bytes: Vec<u8>,
) -> laravel::Result<VaultDocument> {
    Box::pin(vault::store_bytes(
        firm_id,
        NewDocument {
            title,
            kind: "petition",
            legal_case_id: Some(case_id),
            contact_id: None,
            uploaded_by_id: Some(uploader_id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: false,
        },
        bytes,
    ))
    .await
}

pub async fn create_in_progress_deadline(firm_id: i64, case_id: i64, assignee_id: i64) -> laravel::Result<Deadline> {
    create!(Deadline::factory() {
        firm_id: firm_id,
        legal_case_id: case_id,
        assignee_id: Some(assignee_id),
        title: "Contestação cível".to_string(),
        fatal_deadline: date(2027, 3, 15),
        workflow_status: Some(app::models::deadline_workflow::WorkflowStatus::InProgress),
    })
    .await
}

pub fn multipart_receipt_body(
    boundary: &str,
    revision: i64,
    protocol_number: &str,
    filed_at: Option<&str>,
    file_bytes: &[u8],
) -> Vec<u8> {
    let mut body = Vec::new();
    append_text_part(&mut body, boundary, "revision", &revision.to_string());
    append_text_part(&mut body, boundary, "protocol_number", protocol_number);
    if let Some(ts) = filed_at {
        append_text_part(&mut body, boundary, "filed_at", ts);
    }
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        b"Content-Disposition: form-data; name=\"receipt\"; filename=\"recibo.pdf\"\r\nContent-Type: application/pdf\r\n\r\n",
    );
    body.extend_from_slice(file_bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

fn append_text_part(body: &mut Vec<u8>, boundary: &str, name: &str, value: &str) {
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").as_bytes());
}

pub async fn create_simple_package(
    legal_case: &LegalCase,
    actor: &User,
    title: &str,
    petition_kind: &str,
    double_check_required: bool,
) -> laravel::Result<app::models::FilingPackage> {
    app::services::court_filing::create_package(
        legal_case,
        actor,
        app::services::court_filing::CreatePackageInput {
            title: title.to_string(),
            cnj_number: None,
            petition_kind: petition_kind.to_string(),
            deadline_id: None,
            classe_processual: None,
            assunto_processual: None,
            notes: None,
            double_check_required,
        },
    )
    .await
}

pub async fn prepare_ready_package(
    fx: &FilingFixture,
    title: &str,
    petition_kind: &str,
    double_check_required: bool,
) -> laravel::Result<app::models::FilingPackage> {
    let pdf = store_vault_file(fx.firm.id, fx.legal_case.id, fx.admin.id, "Petição", minimal_pdf()).await?;
    let pkg = create_simple_package(&fx.legal_case, &fx.admin, title, petition_kind, double_check_required).await?;
    app::services::court_filing::attach_document(
        &pkg,
        &fx.legal_case,
        &fx.admin,
        app::services::court_filing::AttachDocumentInput {
            vault_document_id: pdf.id,
            role: "petition".to_string(),
            label: None,
        },
    )
    .await?;
    app::services::court_filing::run_preflight(&pkg, &fx.admin).await
}
