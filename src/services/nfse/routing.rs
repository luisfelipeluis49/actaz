//! Pure per-firm NFS-e provider resolution from municipality IBGE, tax regime, and convênio (#439, ADR 0086).
//!
//! Never assumes a default municipality, regime, or provider. Any firm whose municipality/regime
//! has no implemented automated provider receives a plain pt-BR explanation and keeps ADR 0039
//! manual NFS-e recording.

use serde::Serialize;

pub const IBGE_SAO_PAULO: &str = "3550308";

/// Municipal convênio status under LC 214/2025 Art. 62.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MunicipalityConvenio {
    Desconhecido,
    EmissorNacional,
    EmissorProprio,
}

impl MunicipalityConvenio {
    pub fn from_db(value: &str) -> Self {
        match value {
            "emissor_nacional" => Self::EmissorNacional,
            "emissor_proprio" => Self::EmissorProprio,
            _ => Self::Desconhecido,
        }
    }

    pub const fn as_db(self) -> &'static str {
        match self {
            Self::Desconhecido => "desconhecido",
            Self::EmissorNacional => "emissor_nacional",
            Self::EmissorProprio => "emissor_proprio",
        }
    }
}

/// Supported automated NFS-e providers behind the `NfseProvider` trait.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NfseProviderKind {
    SefinNacional,
    SaoPaulo,
}

impl NfseProviderKind {
    pub const fn code(self) -> &'static str {
        match self {
            Self::SefinNacional => "sefin_nacional",
            Self::SaoPaulo => "sao_paulo",
        }
    }

    pub const fn label_pt_br(self) -> &'static str {
        match self {
            Self::SefinNacional => "Sistema Nacional NFS-e (Sefin Nacional)",
            Self::SaoPaulo => "Prefeitura de São Paulo (Nota Fiscal Paulistana)",
        }
    }
}

/// Inputs to the pure provider-resolution decision.
#[derive(Clone, Copy, Debug)]
pub struct ProviderRoutingInput<'a> {
    pub legal_form: &'a str,
    pub municipality_ibge: Option<&'a str>,
    pub op_simp_nac: Option<&'a str>,
    pub municipality_convenio: MunicipalityConvenio,
    pub formerly_simples_migrated: bool,
    pub sao_paulo_provider_available: bool,
}

/// Outcome of resolving which NFS-e system applies to a firm.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProviderRoute {
    Resolved { provider: NfseProviderKind, reason: String },
    Unsupported { reason: String },
}

impl ProviderRoute {
    pub fn provider(&self) -> Option<NfseProviderKind> {
        match self {
            Self::Resolved { provider, .. } => Some(*provider),
            Self::Unsupported { .. } => None,
        }
    }
}

/// Single authoritative function resolving the NFS-e provider for a firm (ADR 0086).
pub fn resolve_provider(input: ProviderRoutingInput<'_>) -> ProviderRoute {
    if input.legal_form == "autonomo_pf" {
        return ProviderRoute::Unsupported {
            reason: "Advogado autônomo (PF) emite recibo/RPA; a emissão eletrônica de NFS-e por e-CNPJ não se aplica. Mantenha o registro manual.".to_owned(),
        };
    }
    let Some(ibge) = input.municipality_ibge.map(str::trim).filter(|v| v.len() == 7) else {
        return ProviderRoute::Unsupported {
            reason: "Informe o código IBGE do município (7 dígitos) nas configurações de NFS-e para identificar o emissor aplicável.".to_owned(),
        };
    };
    let Some(op_simp) = input.op_simp_nac.map(str::trim).filter(|v| !v.is_empty()) else {
        return ProviderRoute::Unsupported {
            reason: "Informe o enquadramento tributário (Simples Nacional ou Não Optante) nas configurações de NFS-e."
                .to_owned(),
        };
    };
    resolve_for_pj(ibge, op_simp, input)
}

fn resolve_for_pj(ibge: &str, op_simp: &str, input: ProviderRoutingInput<'_>) -> ProviderRoute {
    // Resolução CGSN nº 191/2026: ME/EPP Simples Nacional use the Emissor Nacional nationwide since 2026-11-01.
    if op_simp == "3" {
        return ProviderRoute::Resolved {
            provider: NfseProviderKind::SefinNacional,
            reason: "Optante pelo Simples Nacional (ME/EPP): emissão obrigatória pelo Sistema Nacional NFS-e em todo o país (Resolução CGSN nº 191/2026).".to_owned(),
        };
    }
    if op_simp != "1" {
        return ProviderRoute::Unsupported {
            reason: "Enquadramento tributário não suportado para emissão eletrônica automática; mantenha o registro manual da NFS-e.".to_owned(),
        };
    }
    resolve_non_simples(ibge, input)
}

fn resolve_non_simples(ibge: &str, input: ProviderRoutingInput<'_>) -> ProviderRoute {
    if ibge == IBGE_SAO_PAULO {
        return resolve_sao_paulo_non_simples(input);
    }
    if input.municipality_convenio == MunicipalityConvenio::EmissorNacional {
        return ProviderRoute::Resolved {
            provider: NfseProviderKind::SefinNacional,
            reason: "Município conveniado ao Emissor Público Nacional (LC 214/2025, art. 62).".to_owned(),
        };
    }
    ProviderRoute::Unsupported {
        reason: unsupported_non_simples_message(input.municipality_convenio),
    }
}

/// São Paulo decides by the firm's own history with Simples Nacional, never by the convênio field: the
/// city signed the convênio and still issues for everyone who did not migrate (IN SF/SUREM nº 10/2011,
/// art. 1º, § 2º, as amended by IN SF/SUREM nº 13/2026; city notice of 18/12/2026).
fn resolve_sao_paulo_non_simples(input: ProviderRoutingInput<'_>) -> ProviderRoute {
    if input.formerly_simples_migrated {
        return ProviderRoute::Resolved {
            provider: NfseProviderKind::SefinNacional,
            reason: "Escritório em São Paulo anteriormente migrado do Simples Nacional permanece no Sistema Nacional NFS-e (IN SF/SUREM nº 13/2026).".to_owned(),
        };
    }
    if input.sao_paulo_provider_available {
        return ProviderRoute::Resolved {
            provider: NfseProviderKind::SaoPaulo,
            reason: "Não optante pelo Simples Nacional em São Paulo: emissão pelo Web Service municipal (Nota Fiscal Paulistana, Manual v3.4.2).".to_owned(),
        };
    }
    ProviderRoute::Unsupported {
        reason: "Escritórios fora do Simples Nacional em São Paulo emitem pelo Web Service da Prefeitura de São Paulo (Nota Fiscal Paulistana), ainda não habilitado nesta versão. Utilize o registro manual da NFS-e.".to_owned(),
    }
}

fn unsupported_non_simples_message(convenio: MunicipalityConvenio) -> String {
    match convenio {
        MunicipalityConvenio::EmissorProprio => {
            "Este município mantém emissor próprio para empresas fora do Simples Nacional e ainda não possui provedor integrado no ActaZ. Utilize o registro manual da NFS-e.".to_owned()
        }
        MunicipalityConvenio::Desconhecido => {
            "Informe nas configurações de NFS-e se o município aderiu ao Emissor Público Nacional ou mantém emissor próprio para empresas fora do Simples Nacional. Enquanto isso, utilize o registro manual.".to_owned()
        }
        MunicipalityConvenio::EmissorNacional => unreachable!(),
    }
}
