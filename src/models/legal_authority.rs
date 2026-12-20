//! Global official STF/STJ legal-authority corpus models (#215, ADR 0080).
//!
//! Public Brazilian superior-court enunciados are firm-agnostic reference data (no `firm_id`)
//! and never hold client, firm, or sealed-case information.

use laravel::auth::policy;
use laravel::model::model;
use laravel::time::{Timestamp, civil::Date};

use crate::models::{LegalCasePolicy, User};

pub const COURTS: [&str; 2] = ["STF", "STJ"];

pub const KINDS: [&str; 5] = [
    "sumula",
    "sumula_vinculante",
    "tese",
    "tema_repetitivo",
    "repercussao_geral",
];

pub const VALIDITY_STATUSES: [&str; 4] = ["vigente", "cancelada", "superada", "nao_verificada"];

pub const CHANGE_KINDS: [&str; 3] = ["text_changed", "status_changed", "both"];

pub fn kind_label_pt(kind: &str) -> &'static str {
    match kind {
        "sumula" => "Súmula",
        "sumula_vinculante" => "Súmula Vinculante",
        "tese" => "Jurisprudência em Teses",
        "tema_repetitivo" => "Tema Repetitivo",
        "repercussao_geral" => "Repercussão Geral",
        _ => "Autoridade Jurídica",
    }
}

pub fn validity_status_label_pt(status: &str) -> &'static str {
    match status {
        "vigente" => "Vigente",
        "cancelada" => "Cancelada",
        "superada" => "Superada",
        "nao_verificada" => "Não verificada",
        _ => "Desconhecida",
    }
}

pub fn change_kind_label_pt(change_kind: &str) -> &'static str {
    match change_kind {
        "text_changed" => "Alteração de enunciado",
        "status_changed" => "Alteração de vigência",
        "both" => "Alteração de enunciado e vigência",
        _ => "Alteração registrada",
    }
}

pub fn validity_warning_pt(status: &str) -> Option<&'static str> {
    match status {
        "vigente" => None,
        "cancelada" => Some("Atenção: enunciado cancelado pelo tribunal. Não utilize como precedente ativo."),
        "superada" => Some("Atenção: entendimento superado pelo tribunal. Verifique a jurisprudência atual."),
        "nao_verificada" => {
            Some("Vigência não verificada automaticamente; confirme no portal oficial do tribunal antes de citar.")
        }
        _ => Some("Status de vigência desconhecido; confirme no portal oficial do tribunal."),
    }
}

#[model]
pub struct LegalAuthority {
    pub id: i64,
    pub court: String,
    pub kind: String,
    pub identifier: String,
    pub title: String,
    pub enunciado: String,
    pub source_url: String,
    pub edition: String,
    pub published_on: Date,
    pub validity_status: String,
    pub validity_checked_at: Option<Timestamp>,
    pub retrieved_at: Timestamp,
    pub text_sha256: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model]
pub struct LegalAuthorityRevision {
    pub id: i64,
    pub legal_authority_id: i64,
    pub previous_enunciado: String,
    pub new_enunciado: String,
    pub previous_sha256: String,
    pub new_sha256: String,
    pub previous_status: String,
    pub new_status: String,
    pub change_kind: String,
    pub source_url: String,
    pub detected_at: Timestamp,
}

pub struct LegalAuthorityPolicy;

#[policy]
impl LegalAuthorityPolicy {
    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        LegalCasePolicy::view_any(user, firm_id).await
    }
}
