use laravel::prelude::*;
use serde::Serialize;

use crate::http::middleware::{limit_secure_upload, secure_upload_csrf};
use crate::models::{EXPECTED_KINDS, expected_kind_label_pt};

mod documents;
mod dossier;
mod requirements;

pub use dossier::dossier_section;
pub use requirements::{AttachInput, DecisionInput, RequirementInput};

use documents::{attach, decide, revalidate, upload};
use requirements::{destroy, store, update_requirement};

pub fn routes(route: &mut Router) {
    route.post("/erp/juridico/processos/{case_id}/documentos-exigidos", store);
    route.put(
        "/erp/juridico/processos/{case_id}/documentos-exigidos/{id}",
        update_requirement,
    );
    route.delete("/erp/juridico/processos/{case_id}/documentos-exigidos/{id}", destroy);
    route
        .post(
            "/erp/juridico/processos/{case_id}/documentos-exigidos/{id}/upload",
            upload,
        )
        .middleware(limit_secure_upload(11))
        .middleware(secure_upload_csrf);
    route.post(
        "/erp/juridico/processos/{case_id}/documentos-exigidos/{id}/vincular",
        attach,
    );
    route.post(
        "/erp/juridico/processos/{case_id}/documentos-exigidos/{id}/validar",
        revalidate,
    );
    route.post(
        "/erp/juridico/processos/{case_id}/documentos-exigidos/{id}/decisao",
        decide,
    );
}

#[derive(Serialize)]
pub struct DocumentRequirementView {
    pub id: i64,
    pub label: String,
    pub label_unreadable: bool,
    pub expected_kind: String,
    pub expected_kind_label: &'static str,
    pub max_age_days: Option<i32>,
    pub status: String,
    pub manual_validation: bool,
    pub contact_id: i64,
    pub contact_name: Option<String>,
    pub vault_document_id: Option<i64>,
    pub vault_document_title: Option<String>,
    pub reviewed_by_name: Option<String>,
    pub reviewed_at: Option<laravel::time::Timestamp>,
    pub review_notes: Option<String>,
    pub latest_result: Option<ValidationResultView>,
    pub history: Vec<ValidationResultView>,
    pub portal_requested: bool,
    pub portal_instruction: Option<String>,
    pub portal_instruction_unreadable: bool,
    pub portal_due_on: Option<laravel::time::civil::Date>,
    pub portal_client_message: Option<String>,
    pub portal_client_message_unreadable: bool,
}

#[derive(Serialize)]
pub struct ValidationResultView {
    pub id: i64,
    pub vault_document_id: i64,
    pub outcome: String,
    pub detected_kind: String,
    pub detected_kind_label: &'static str,
    pub kind_matches: Option<bool>,
    pub legibility: String,
    pub detected_issue_date: Option<String>,
    pub detected_expiry_date: Option<String>,
    pub age_days: Option<i32>,
    pub within_max_age: Option<bool>,
    pub holder_name_matches: String,
    pub completeness: String,
    pub confidence: String,
    pub issues: Vec<String>,
    pub summary: Option<String>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub request_id: Option<String>,
    pub created_at: laravel::time::Timestamp,
}

#[derive(Serialize)]
pub struct ExpectedKindOption {
    pub value: &'static str,
    pub label: &'static str,
}

#[derive(Serialize)]
pub struct CaseContactOption {
    pub id: i64,
    pub name: String,
}

#[derive(Serialize)]
pub struct CaseVaultOption {
    pub id: i64,
    pub title: String,
    pub mime_type: String,
}

pub fn expected_kind_options() -> Vec<ExpectedKindOption> {
    EXPECTED_KINDS
        .iter()
        .map(|&value| ExpectedKindOption {
            value,
            label: expected_kind_label_pt(value),
        })
        .collect()
}
