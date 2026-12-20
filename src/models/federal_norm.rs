//! Global versioned Brazilian federal legislation corpus models (#216, ADR 0081).
//!
//! Public federal legislation is firm-agnostic reference data (no `firm_id`)
//! and never holds client, firm, or sealed-case information.

use laravel::auth::policy;
use laravel::model::model;
use laravel::time::Timestamp;
use serde_json::Value;

use crate::models::{LegalCasePolicy, User};

pub const NORM_TYPES: [&str; 7] = [
    "constituicao",
    "lei_complementar",
    "lei_ordinaria",
    "decreto_lei",
    "decreto",
    "medida_provisoria",
    "emenda_constitucional",
];

pub const NORM_VALIDITY_STATUSES: [&str; 4] = ["vigente", "parcialmente_revogada", "revogada", "nao_verificada"];

pub const NORM_CHANGE_KINDS: [&str; 4] = ["norm_updated", "article_added", "article_amended", "article_revoked"];

pub fn norm_type_label_pt(norm_type: &str) -> &'static str {
    match norm_type {
        "constituicao" => "Constituição Federal",
        "lei_complementar" => "Lei Complementar",
        "lei_ordinaria" => "Lei Ordinária",
        "decreto_lei" => "Decreto-Lei",
        "decreto" => "Decreto",
        "medida_provisoria" => "Medida Provisória",
        "emenda_constitucional" => "Emenda Constitucional",
        _ => "Norma Federal",
    }
}

pub fn norm_validity_label_pt(status: &str) -> &'static str {
    match status {
        "vigente" => "Vigente",
        "parcialmente_revogada" => "Parcialmente revogada",
        "revogada" => "Revogada",
        "nao_verificada" => "Não verificada",
        _ => "Desconhecida",
    }
}

pub fn norm_change_kind_label_pt(change_kind: &str) -> &'static str {
    match change_kind {
        "norm_updated" => "Norma atualizada",
        "article_added" => "Artigo incluído",
        "article_amended" => "Redação alterada",
        "article_revoked" => "Artigo revogado",
        _ => "Alteração registrada",
    }
}

pub fn norm_validity_warning_pt(status: &str) -> Option<&'static str> {
    match status {
        "vigente" => None,
        "parcialmente_revogada" => {
            Some("Atenção: norma parcialmente revogada. Verifique a vigência de cada dispositivo.")
        }
        "revogada" => Some("Atenção: norma revogada. Não utilize como legislação vigente."),
        "nao_verificada" => {
            Some("Vigência não verificada automaticamente; confirme no portal oficial do Planalto antes de citar.")
        }
        _ => Some("Status de vigência desconhecido; confirme no portal oficial do Planalto."),
    }
}

#[model]
pub struct FederalNorm {
    pub id: i64,
    pub urn: String,
    pub norm_type: String,
    pub code: String,
    pub number: String,
    pub year: i32,
    pub title: String,
    pub ementa: String,
    pub source_url: String,
    pub content_sha256: String,
    pub validity_status: String,
    pub validity_checked_at: Option<Timestamp>,
    pub fetched_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model]
pub struct FederalNormArticle {
    pub id: i64,
    pub federal_norm_id: i64,
    pub article_key: String,
    pub article_label: String,
    pub caput: String,
    pub paragraphs_json: Value,
    pub incisos_json: Value,
    pub full_text: String,
    pub revoked: bool,
    pub revoked_by: Option<String>,
    pub redacao_dada_por: Option<String>,
    pub source_url: String,
    pub content_sha256: String,
    pub fetched_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model]
pub struct FederalNormRevision {
    pub id: i64,
    pub federal_norm_id: i64,
    pub article_key: Option<String>,
    pub change_kind: String,
    pub previous_sha256: Option<String>,
    pub new_sha256: String,
    pub redacao_dada_por: Option<String>,
    pub revoked_by: Option<String>,
    pub source_url: String,
    pub detected_at: Timestamp,
}

pub struct FederalNormPolicy;

#[policy]
impl FederalNormPolicy {
    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        LegalCasePolicy::view_any(user, firm_id).await
    }
}
