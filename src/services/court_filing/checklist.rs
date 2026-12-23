//! Pure deterministic CNJ court classifier, per-court filing profile, pre-flight checklist,
//! and package manifest hashing (#212, ADR 0079).

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::support::cnj::CnjNumber;

const MIB: i64 = 1024 * 1024;
const PETITION_MIMES: &[&str] = &["application/pdf"];
const ATTACHMENT_MIMES: &[&str] = &["application/pdf", "image/jpeg", "image/png"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CourtSystem {
    Pje,
    Esaj,
    Eproc,
    Projudi,
    Stf,
    Stj,
    Other,
}

impl CourtSystem {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pje => "pje",
            Self::Esaj => "esaj",
            Self::Eproc => "eproc",
            Self::Projudi => "projudi",
            Self::Stf => "stf",
            Self::Stj => "stj",
            Self::Other => "other",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Pje => "PJe",
            Self::Esaj => "e-SAJ",
            Self::Eproc => "eproc",
            Self::Projudi => "Projudi",
            Self::Stf => "Portal STF",
            Self::Stj => "Portal STJ",
            Self::Other => "Portal do Tribunal",
        }
    }

    /// Default per-file and total package limits documented per court ecosystem.
    pub const fn size_limits_bytes(self) -> (i64, i64) {
        match self {
            Self::Pje | Self::Projudi => (5 * MIB, 30 * MIB),
            Self::Eproc | Self::Other => (10 * MIB, 50 * MIB),
            Self::Esaj | Self::Stf | Self::Stj => (30 * MIB, 100 * MIB),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct CourtFilingProfile {
    pub court_code: String,
    pub court_system: &'static str,
    pub court_label: &'static str,
    pub max_single_file_bytes: i64,
    pub max_total_bytes: i64,
    pub accepted_petition_mimes: &'static [&'static str],
    pub accepted_attachment_mimes: &'static [&'static str],
    pub guidance: &'static [&'static str],
}

#[derive(Clone, Debug)]
pub struct PreflightAttachmentInput {
    pub position: i32,
    pub role: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub document_sha256: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct PreflightItem {
    pub code: &'static str,
    pub label: &'static str,
    pub passed: bool,
    pub required: bool,
    pub detail: String,
}

/// Strictly non-PII pre-flight report safe for JSONB storage (never includes case title, CNJ, or party names).
#[derive(Clone, Debug, Serialize)]
pub struct PreflightReport {
    pub passed: bool,
    pub court_code: String,
    pub court_system: &'static str,
    pub court_label: &'static str,
    pub max_single_file_bytes: i64,
    pub max_total_bytes: i64,
    pub attachment_count: usize,
    pub total_bytes: i64,
    pub items: Vec<PreflightItem>,
}

pub fn classify_system(segment: u8, tribunal: u8) -> CourtSystem {
    match segment {
        1 => CourtSystem::Stf,
        3 => CourtSystem::Stj,
        4 => match tribunal {
            2 | 4 | 6 => CourtSystem::Eproc,
            1 | 3 | 5 => CourtSystem::Pje,
            _ => CourtSystem::Other,
        },
        5 | 6 => CourtSystem::Pje,
        8 => classify_state_court(tribunal),
        _ => CourtSystem::Other,
    }
}

fn classify_state_court(tribunal: u8) -> CourtSystem {
    match tribunal {
        1 | 2 | 4 | 6 | 12 | 26 => CourtSystem::Esaj,
        21 | 24 | 27 => CourtSystem::Eproc,
        3 | 9 | 16 | 22 | 23 => CourtSystem::Projudi,
        5 | 7 | 8 | 10 | 11 | 13..=15 | 17..=20 | 25 => CourtSystem::Pje,
        _ => CourtSystem::Other,
    }
}

pub fn profile_for_cnj(cnj: &CnjNumber) -> CourtFilingProfile {
    let system = classify_system(cnj.segment(), cnj.tribunal_code());
    build_profile(cnj.court_code(), system)
}

pub fn profile_for_code(court_code: &str) -> CourtFilingProfile {
    let parsed = court_code
        .split_once('.')
        .and_then(|(s, t)| Some((s.parse::<u8>().ok()?, t.parse::<u8>().ok()?)));
    let system = parsed.map_or(CourtSystem::Other, |(s, t)| classify_system(s, t));
    let code = if court_code.trim().is_empty() {
        "0.00".to_string()
    } else {
        court_code.trim().to_string()
    };
    build_profile(code, system)
}

fn build_profile(court_code: String, system: CourtSystem) -> CourtFilingProfile {
    let (max_single_file_bytes, max_total_bytes) = system.size_limits_bytes();
    CourtFilingProfile {
        court_code,
        court_system: system.as_str(),
        court_label: system.label(),
        max_single_file_bytes,
        max_total_bytes,
        accepted_petition_mimes: PETITION_MIMES,
        accepted_attachment_mimes: ATTACHMENT_MIMES,
        guidance: guidance_for(system),
    }
}

fn guidance_for(system: CourtSystem) -> &'static [&'static str] {
    match system {
        CourtSystem::Pje => &[
            "Petição principal em PDF/A assinado (limite padrão de 5 MB por arquivo no PJe).",
            "Ordene e nomeie os anexos de forma clara antes do envio no portal.",
        ],
        CourtSystem::Esaj => &[
            "Petição principal em PDF (limite padrão de 30 MB por arquivo no e-SAJ).",
            "Confira a classe e o assunto processual antes de confirmar o protocolo.",
        ],
        CourtSystem::Eproc => &[
            "Petição principal em PDF (limite padrão de 10 MB por arquivo no eproc).",
            "Verifique a procuração e o evento processual correspondente.",
        ],
        CourtSystem::Projudi => &[
            "Petição principal em PDF (limite padrão de 5 MB por arquivo no Projudi).",
            "Classifique cada anexo conforme o tipo documental do tribunal.",
        ],
        CourtSystem::Stf | CourtSystem::Stj => &[
            "Protocolo assistido recomendado no portal do Tribunal Superior (limite de 30 MB por arquivo).",
            "Verifique preparo, procuração e peça principal em PDF/A.",
        ],
        CourtSystem::Other => &["Petição principal em PDF e anexos conferidos conforme as regras do juízo."],
    }
}

/// Evaluates all deterministic pre-flight rules. Returns a strictly non-PII report.
pub fn evaluate_preflight(
    cnj_input: &str,
    petition_kind: &str,
    attachments: &[PreflightAttachmentInput],
    has_linked_deadline: bool,
) -> PreflightReport {
    let cnj = CnjNumber::parse(cnj_input).ok();
    let profile = cnj
        .as_ref()
        .map(profile_for_cnj)
        .unwrap_or_else(|| build_profile("0.00".to_string(), CourtSystem::Other));
    let total_bytes: i64 = attachments.iter().map(|a| a.size_bytes).sum();
    let items = build_preflight_items(
        cnj.is_some(),
        petition_kind,
        attachments,
        &profile,
        total_bytes,
        has_linked_deadline,
    );
    let passed = items.iter().filter(|i| i.required).all(|i| i.passed);
    PreflightReport {
        passed,
        court_code: profile.court_code,
        court_system: profile.court_system,
        court_label: profile.court_label,
        max_single_file_bytes: profile.max_single_file_bytes,
        max_total_bytes: profile.max_total_bytes,
        attachment_count: attachments.len(),
        total_bytes,
        items,
    }
}

fn build_preflight_items(
    cnj_valid: bool,
    petition_kind: &str,
    attachments: &[PreflightAttachmentInput],
    profile: &CourtFilingProfile,
    total_bytes: i64,
    has_linked_deadline: bool,
) -> Vec<PreflightItem> {
    let mut items = vec![
        check_cnj(cnj_valid),
        check_petition_present(attachments),
        check_petition_pdf(attachments),
        check_attachment_mimes(attachments),
        check_single_file_sizes(attachments, profile.max_single_file_bytes),
        check_total_size(total_bytes, profile.max_total_bytes),
    ];
    if petition_kind == "peticao_inicial" {
        items.push(check_procuracao_recommended(attachments));
    }
    if has_linked_deadline {
        items.push(PreflightItem {
            code: "deadline_linked",
            label: "Prazo vinculado revisado",
            passed: true,
            required: false,
            detail: "Prazo processual vinculado para registro automático do comprovante.".to_string(),
        });
    }
    items
}

fn check_cnj(valid: bool) -> PreflightItem {
    PreflightItem {
        code: "cnj_valid",
        label: "Número CNJ válido (Res. CNJ 65/2008)",
        passed: valid,
        required: true,
        detail: if valid {
            "Formato e dígito verificador conferidos.".to_string()
        } else {
            "Informe um número CNJ válido de 20 dígitos antes de confirmar.".to_string()
        },
    }
}

fn check_petition_present(attachments: &[PreflightAttachmentInput]) -> PreflightItem {
    let count = attachments.iter().filter(|a| a.role == "petition").count();
    PreflightItem {
        code: "petition_present",
        label: "Petição principal anexada",
        passed: count >= 1,
        required: true,
        detail: if count >= 1 {
            format!("{count} petição(ões) principal(is) no pacote.")
        } else {
            "Anexe ao menos um documento com o papel de petição principal.".to_string()
        },
    }
}

fn check_petition_pdf(attachments: &[PreflightAttachmentInput]) -> PreflightItem {
    let petitions: Vec<_> = attachments.iter().filter(|a| a.role == "petition").collect();
    let passed = !petitions.is_empty() && petitions.iter().all(|a| PETITION_MIMES.contains(&a.mime_type.as_str()));
    PreflightItem {
        code: "petition_pdf",
        label: "Petição principal em formato PDF",
        passed,
        required: true,
        detail: if passed {
            "Todas as petições principais estão em application/pdf.".to_string()
        } else {
            "A petição principal deve estar em formato PDF (application/pdf).".to_string()
        },
    }
}

fn check_attachment_mimes(attachments: &[PreflightAttachmentInput]) -> PreflightItem {
    let unsupported = attachments
        .iter()
        .filter(|a| !ATTACHMENT_MIMES.contains(&a.mime_type.as_str()))
        .count();
    PreflightItem {
        code: "attachment_mimes",
        label: "Tipos de arquivo aceitos pelo tribunal",
        passed: unsupported == 0,
        required: true,
        detail: if unsupported == 0 {
            "Todos os anexos possuem tipo MIME aceito (PDF, JPEG ou PNG).".to_string()
        } else {
            format!("{unsupported} anexo(s) com tipo de arquivo não aceito.")
        },
    }
}

fn check_single_file_sizes(attachments: &[PreflightAttachmentInput], max_single: i64) -> PreflightItem {
    let oversized = attachments.iter().filter(|a| a.size_bytes > max_single).count();
    let limit_mb = max_single / MIB;
    PreflightItem {
        code: "single_file_size",
        label: "Limite individual por arquivo",
        passed: oversized == 0,
        required: true,
        detail: if oversized == 0 {
            format!("Todos os arquivos respeitam o limite de {limit_mb} MB.")
        } else {
            format!("{oversized} arquivo(s) excedem o limite individual de {limit_mb} MB.")
        },
    }
}

fn check_total_size(total_bytes: i64, max_total: i64) -> PreflightItem {
    let limit_mb = max_total / MIB;
    PreflightItem {
        code: "total_package_size",
        label: "Limite total do pacote",
        passed: total_bytes <= max_total,
        required: true,
        detail: if total_bytes <= max_total {
            format!("Tamanho total dentro do limite de {limit_mb} MB.")
        } else {
            format!("O pacote ultrapassa o limite total de {limit_mb} MB.")
        },
    }
}

fn check_procuracao_recommended(attachments: &[PreflightAttachmentInput]) -> PreflightItem {
    let has_procuracao = attachments.iter().any(|a| a.role == "procuracao");
    PreflightItem {
        code: "procuracao_check",
        label: "Procuração anexada (petição inicial)",
        passed: has_procuracao,
        required: false,
        detail: if has_procuracao {
            "Procuração incluída no pacote.".to_string()
        } else {
            "Recomendado anexar procuração para petição inicial (art. 104 CPC).".to_string()
        },
    }
}

/// Deterministic SHA-256 over the ordered package manifest (CNJ digits, court code, petition kind, and attachments).
pub fn compute_manifest_sha256(
    cnj_digits: &str,
    court_code: &str,
    petition_kind: &str,
    attachments: &[PreflightAttachmentInput],
) -> String {
    let mut sorted: Vec<&PreflightAttachmentInput> = attachments.iter().collect();
    sorted.sort_by_key(|a| (a.position, a.role.as_str(), a.document_sha256.as_str()));
    let mut hasher = Sha256::new();
    hasher.update(b"actaz:filing-package:v1\n");
    hasher.update(cnj_digits.as_bytes());
    hasher.update(b"\n");
    hasher.update(court_code.as_bytes());
    hasher.update(b"\n");
    hasher.update(petition_kind.as_bytes());
    hasher.update(b"\n");
    for item in sorted {
        let line = format!(
            "{}:{}:{}:{}\n",
            item.position, item.role, item.document_sha256, item.size_bytes
        );
        hasher.update(line.as_bytes());
    }
    hex::encode(hasher.finalize())
}

#[derive(Clone, Debug)]
pub struct ConfirmedAttachmentInput {
    pub position: i32,
    pub role: String,
    pub document_sha256: String,
    pub size_bytes: i64,
    pub confidentiality_level: String,
}

/// Deterministic SHA-256 over the confirmed package manifest INCLUDING the case's secrecy
/// (`is_sealed`, `confidentiality_level`) and every attachment's current Vault `confidentiality_level` (#457).
pub fn compute_confirmed_manifest_sha256(
    cnj_digits: &str,
    court_code: &str,
    petition_kind: &str,
    case_is_sealed: bool,
    case_confidentiality_level: &str,
    attachments: &[ConfirmedAttachmentInput],
) -> String {
    let mut sorted: Vec<&ConfirmedAttachmentInput> = attachments.iter().collect();
    sorted.sort_by_key(|a| (a.position, a.role.as_str(), a.document_sha256.as_str()));
    let mut hasher = Sha256::new();
    hasher.update(b"actaz:filing-package:v2\n");
    hasher.update(cnj_digits.as_bytes());
    hasher.update(b"\n");
    hasher.update(court_code.as_bytes());
    hasher.update(b"\n");
    hasher.update(petition_kind.as_bytes());
    hasher.update(b"\n");
    hasher.update(if case_is_sealed { b"sealed=1\n" } else { b"sealed=0\n" });
    hasher.update(case_confidentiality_level.as_bytes());
    hasher.update(b"\n");
    for item in sorted {
        let line = format!(
            "{}:{}:{}:{}:{}\n",
            item.position, item.role, item.document_sha256, item.size_bytes, item.confidentiality_level
        );
        hasher.update(line.as_bytes());
    }
    hex::encode(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_major_brazilian_courts_deterministically() {
        let tjsp = CnjNumber::parse("1000123-35.2024.8.26.0100").unwrap();
        assert_eq!(profile_for_cnj(&tjsp).court_system, "esaj");
        assert_eq!(profile_for_cnj(&tjsp).max_single_file_bytes, 30 * MIB);

        let trt2 = CnjNumber::parse("0001234-32.2023.5.02.0001").unwrap();
        assert_eq!(profile_for_cnj(&trt2).court_system, "pje");
        assert_eq!(profile_for_cnj(&trt2).max_single_file_bytes, 5 * MIB);

        let stf = CnjNumber::parse("0000001-47.2010.1.00.0000").unwrap();
        assert_eq!(profile_for_cnj(&stf).court_system, "stf");
        assert_eq!(profile_for_cnj(&stf).max_single_file_bytes, 30 * MIB);
    }

    #[test]
    fn preflight_rejects_invalid_cnj_non_pdf_petition_and_oversized_files() {
        let bad_cnj = evaluate_preflight("1000123-00.2024.8.26.0100", "manifestacao", &[], false);
        assert!(!bad_cnj.passed);

        let non_pdf = PreflightAttachmentInput {
            position: 1,
            role: "petition".to_string(),
            mime_type: "image/png".to_string(),
            size_bytes: 1024,
            document_sha256: "abc".to_string(),
        };
        let report = evaluate_preflight("0001234-32.2023.5.02.0001", "manifestacao", &[non_pdf], false);
        assert!(!report.passed);

        let oversized_pje = PreflightAttachmentInput {
            position: 1,
            role: "petition".to_string(),
            mime_type: "application/pdf".to_string(),
            size_bytes: 6 * MIB,
            document_sha256: "def".to_string(),
        };
        let report = evaluate_preflight("0001234-32.2023.5.02.0001", "manifestacao", &[oversized_pje], false);
        assert!(!report.passed);
    }

    #[test]
    fn manifest_sha256_is_deterministic_and_sensitive_to_changes() {
        let a = PreflightAttachmentInput {
            position: 1,
            role: "petition".to_string(),
            mime_type: "application/pdf".to_string(),
            size_bytes: 2048,
            document_sha256: "111".to_string(),
        };
        let b = PreflightAttachmentInput {
            position: 2,
            role: "evidence".to_string(),
            mime_type: "application/pdf".to_string(),
            size_bytes: 4096,
            document_sha256: "222".to_string(),
        };
        let h1 = compute_manifest_sha256("10001233520248260100", "8.26", "manifestacao", &[a.clone(), b.clone()]);
        let h2 = compute_manifest_sha256("10001233520248260100", "8.26", "manifestacao", &[b.clone(), a.clone()]);
        let h3 = compute_manifest_sha256("10001233520248260100", "8.26", "manifestacao", std::slice::from_ref(&a));
        let h4 = compute_manifest_sha256("10001242020248260100", "8.26", "manifestacao", &[a, b]);
        assert_eq!(h1, h2);
        assert_ne!(h1, h3);
        assert_ne!(h1, h4);
    }
}
