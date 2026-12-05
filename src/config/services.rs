use laravel::config::Section;

#[derive(Debug, Clone, Section)]
pub struct Sentry {
    #[env("SENTRY_DSN")]
    pub dsn: Option<String>,
}

/// Google Gemini (Google AI Studio key), used by the website assistant (ADR 0010).
#[derive(Clone, Section)]
pub struct Gemini {
    /// API key from Google AI Studio. Without it the assistant replies that it is unavailable and offers the
    /// lead form.
    #[env("GEMINI_API_KEY")]
    pub api_key: Option<String>,

    /// Chat models to try in order, comma-separated. Defaults to `DEFAULT_CHAT_MODELS`.
    #[env("GEMINI_CHAT_MODELS", separator = ",")]
    pub chat_models: Option<Vec<String>>,

    /// Text embedding model for future pgvector RAG use.
    #[env("GEMINI_EMBEDDING_MODEL")]
    pub embedding_model: Option<String>,
}

impl Gemini {
    /// Models tried in order when `GEMINI_CHAT_MODELS` is not set.
    pub const DEFAULT_CHAT_MODELS: &[&str] = &["gemini-3.5-flash-lite", "gemini-3.6-flash"];

    pub fn models(&self) -> Vec<String> {
        let models: Vec<String> = self
            .chat_models
            .iter()
            .flatten()
            .map(|m| m.trim().to_string())
            .filter(|m| !m.is_empty())
            .collect();
        if models.is_empty() {
            Self::DEFAULT_CHAT_MODELS.iter().map(ToString::to_string).collect()
        } else {
            models
        }
    }

    pub fn embedding_model(&self) -> String {
        self.embedding_model
            .as_deref()
            .map(str::trim)
            .filter(|model| !model.is_empty())
            .unwrap_or(crate::services::agents::gemini::DEFAULT_EMBEDDING_MODEL)
            .to_string()
    }

    pub fn is_configured(&self) -> bool {
        self.api_key.as_deref().is_some_and(|key| !key.trim().is_empty())
    }
}

/// TJSP holiday and suspension feed (#25, spike 0008 §2.1). Undocumented endpoints, so the import is off by default
/// and only ever creates suggestions that a user with `law.calendar.manage` approves.
#[derive(Clone, Debug, Section)]
pub struct TjspCalendar {
    #[env("TJSP_CALENDAR_IMPORT_ENABLED", default = false)]
    pub enabled: bool,

    /// Municipality names to query (TJSP returns statewide and municipal rows together). Defaults to São Paulo.
    #[env("TJSP_CALENDAR_MUNICIPALITIES", separator = ",")]
    pub municipalities: Option<Vec<String>>,
}

impl TjspCalendar {
    pub fn municipality_names(&self) -> Vec<String> {
        let names: Vec<String> = self
            .municipalities
            .iter()
            .flatten()
            .map(|m| m.trim().to_string())
            .filter(|m| !m.is_empty())
            .collect();
        if names.is_empty() {
            vec!["São Paulo".to_string()]
        } else {
            names
        }
    }
}

/// DJEN publication import (#27, ADR 0013, ADR 0016 decision 4). On by default since #107 (#81 round 2, F1), under
/// limits: targeted queries only (active members' OAB pairs and registered cases' CNJ numbers), the process-wide rate
/// limiter, and unmatched items discarded. Whole cadernos are ruled out (F1), so `caderno_enabled` is a separate
/// switch that the import never turns on.
#[derive(Clone, Section)]
pub struct Djen {
    /// The scheduled targeted import. On by default (#107); `DJEN_IMPORT_ENABLED=false` turns it off.
    #[env("DJEN_IMPORT_ENABLED", default = true)]
    pub import_enabled: bool,

    /// Base URL of the public Comunica API.
    #[env("DJEN_BASE_URL", default = "https://comunicaapi.pje.jus.br/api/v1")]
    pub base_url: String,

    /// Daily tribunal freshness check (#90), on top of `DJEN_IMPORT_ENABLED`.
    #[env("DJEN_FRESHNESS_ENABLED", default = false)]
    pub freshness_enabled: bool,

    /// Business days without a batch (counted with the court calendar) after which a tribunal is flagged.
    #[env("DJEN_FRESHNESS_BUSINESS_DAYS", default = 2)]
    pub freshness_business_days: u32,

    /// Daily caderno reconciliation (#89). Downloads whole cadernos (up to about 130 MB a day for TJSP), which #81
    /// round 2 F1 rules out, so it stays off: it needs its own `DJEN_CADERNO_ENABLED=true`, never set in production
    /// while F1 stands, and turning the import on never turns it on.
    #[env("DJEN_CADERNO_ENABLED", default = false)]
    pub caderno_enabled: bool,
}

/// Domicílio Judicial Eletrônico for client companies (#82, ADR 0020). The listing job is **off by default** and, once
/// on, lists only client companies whose J1 checklist is complete and whose monitoring was turned on. The URLs are
/// the production ones from the CNJ OpenAPI (`https://gateway.cloud.pje.jus.br/domicilio-eletronico/v3/api-docs`,
/// checked 2026-12-03); the endpoint paths live in `services::domicilio::client`.
#[derive(Clone, Section)]
pub struct Domicilio {
    /// The scheduled metadata listing (J2). Off until the CNJ homologation test of J2 passes.
    #[env("DOMICILIO_SYNC_ENABLED", default = false)]
    pub sync_enabled: bool,

    /// API gateway (`servers[0].url` of the production OpenAPI).
    #[env(
        "DOMICILIO_BASE_URL",
        default = "https://gateway.cloud.pje.jus.br/domicilio-eletronico"
    )]
    pub base_url: String,

    /// CNJ SSO token endpoint (OAuth2 `client_credentials`).
    #[env(
        "DOMICILIO_TOKEN_URL",
        default = "https://sso.cloud.pje.jus.br/auth/realms/pje/protocol/openid-connect/token"
    )]
    pub token_url: String,
}

/// Firm-scoped CRM screening fails closed when it exceeds this candidate budget.
#[derive(Clone, Section)]
pub struct CrmConflicts {
    #[env("CRM_CONFLICT_MAX_CANDIDATES", default = 10_000)]
    pub max_candidates: i64,
}
