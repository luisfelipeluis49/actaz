//! Why the "IA no ERP" is off, so that each screen can say what is missing and to whom to go (#519).

use serde::Serialize;

use crate::config::services::Gemini;
use crate::models::{Firm, FirmPolicy, User};

/// The page where an administrator of the firm switches the AI on.
pub const ERP_AI_SETTINGS_PATH: &str = "/adm/site-identity";

/// The first thing that is missing. What the server lacks comes before what the firm lacks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErpAiOff {
    /// The server has no Google Gemini API key.
    ServerKey,
    /// The server does not confirm that the Gemini account is a paid one.
    ServerTerms,
    /// The firm has the AI switched off.
    SwitchedOff,
    /// The AI is switched on, but the confirmation or the international transfer data is missing.
    NotAccepted,
}

impl ErpAiOff {
    /// Only the person who runs the server can set what is missing.
    pub const fn is_on_the_server(self) -> bool {
        matches!(self, Self::ServerKey | Self::ServerTerms)
    }

    /// The answer to a request that needs the AI.
    pub const fn refusal(self) -> &'static str {
        match self {
            Self::ServerKey | Self::ServerTerms => {
                "A IA não está configurada no servidor do ActaZ. Fale com quem cuida da instalação."
            }
            Self::SwitchedOff => {
                "A IA no ERP está desativada neste escritório. Um administrador pode ativá-la em Identidade do site."
            }
            Self::NotAccepted => {
                "Falta o aceite do escritório para usar a IA no ERP. Um administrador pode dá-lo em Identidade do site."
            }
        }
    }
}

/// What the server lacks, whatever the firms chose.
pub fn server_ai_off(gemini: &Gemini) -> Option<ErpAiOff> {
    if gemini.api_key.as_deref().is_none_or(|key| key.trim().is_empty()) {
        return Some(ErpAiOff::ServerKey);
    }
    (!gemini.paid_services).then_some(ErpAiOff::ServerTerms)
}

/// Why the AI is off for this firm; `None` when it is on.
pub fn erp_ai_off(gemini: &Gemini, firm: Option<&Firm>) -> Option<ErpAiOff> {
    if let Some(off) = server_ai_off(gemini) {
        return Some(off);
    }
    let Some(identity) = firm.and_then(|firm| firm.public_site_identity.as_ref()) else {
        return Some(ErpAiOff::SwitchedOff);
    };
    if identity.erp_ai_is_enabled() {
        return None;
    }
    Some(if identity.erp_ai_enabled {
        ErpAiOff::NotAccepted
    } else {
        ErpAiOff::SwitchedOff
    })
}

/// What a screen is told: the reason and, when this person can act on it, the page where to do so.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct ErpAiOffNotice {
    pub reason: ErpAiOff,
    pub href: Option<&'static str>,
}

pub async fn erp_ai_off_notice(user: &User, gemini: &Gemini, firm: &Firm) -> Option<ErpAiOffNotice> {
    let reason = erp_ai_off(gemini, Some(firm))?;
    let may_open = !reason.is_on_the_server() && FirmPolicy::manage_site_identity(user, firm).await;
    Some(ErpAiOffNotice {
        reason,
        href: may_open.then_some(ERP_AI_SETTINGS_PATH),
    })
}
