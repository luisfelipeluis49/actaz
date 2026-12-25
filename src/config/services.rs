use laravel::config::Section;

#[derive(Debug, Clone, Section)]
pub struct Sentry {
    #[env("SENTRY_DSN")]
    pub dsn: Option<String>,
}

/// Microsoft 365 Entra ID app registration for delegated OneDrive/SharePoint connectors (ADR 0053).
#[derive(Clone, Section)]
pub struct MicrosoftConnector {
    #[env("MICROSOFT_CLIENT_ID")]
    pub client_id: Option<String>,

    #[env("MICROSOFT_CLIENT_SECRET")]
    pub client_secret: Option<String>,

    #[env("MICROSOFT_TENANT")]
    pub tenant: Option<String>,
}

impl MicrosoftConnector {
    pub const DEFAULT_TENANT: &str = "organizations";

    pub fn is_configured(&self) -> bool {
        self.client_id.as_deref().is_some_and(|v| !v.trim().is_empty())
            && self.client_secret.as_deref().is_some_and(|v| !v.trim().is_empty())
    }

    pub fn tenant(&self) -> &str {
        self.tenant
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .unwrap_or(Self::DEFAULT_TENANT)
    }
}

/// Google Gemini (Google AI Studio key), used by the website assistant (ADR 0010).
#[derive(Clone, Section)]
pub struct Gemini {
    /// API key from Google AI Studio. Without it the assistant replies that it is unavailable and offers the
    /// lead form.
    #[env("GEMINI_API_KEY")]
    pub api_key: Option<String>,

    /// Explicitly confirms the paid Gemini API terms are enabled for provider processing.
    #[env("GEMINI_PAID_SERVICES", default = false)]
    pub paid_services: bool,

    /// Chat models asked after the selected tier's model failed, comma-separated. The Fast model when unset or
    /// blank; `none` for no fallback.
    #[env("GEMINI_CHAT_MODELS", separator = ",")]
    pub chat_models: Option<Vec<String>>,

    /// Model used for Fast requests.
    #[env("GEMINI_FAST_MODEL")]
    pub fast_model: Option<String>,

    /// Model used for Balanced requests.
    #[env("GEMINI_BALANCED_MODEL")]
    pub balanced_model: Option<String>,

    /// Model used for Reasoning requests.
    #[env("GEMINI_REASONING_MODEL")]
    pub reasoning_model: Option<String>,

    /// Text embedding model for future pgvector RAG use.
    #[env("GEMINI_EMBEDDING_MODEL")]
    pub embedding_model: Option<String>,
}

impl Gemini {
    pub const DEFAULT_FAST_MODEL: &str = "gemini-3.5-flash-lite";
    pub const DEFAULT_BALANCED_MODEL: &str = "gemini-3.8-flash";
    pub const DEFAULT_REASONING_MODEL: &str = "gemini-3.8-flash";
    pub const DEFAULT_EMBEDDING_MODEL: &str = "gemini-embedding-001";

    fn env_model(value: Option<&String>, default: &str) -> String {
        value
            .map(String::as_str)
            .map(str::trim)
            .filter(|model| !model.is_empty())
            .unwrap_or(default)
            .to_string()
    }

    pub fn fast_model(&self) -> String {
        Self::env_model(self.fast_model.as_ref(), Self::DEFAULT_FAST_MODEL)
    }

    pub fn balanced_model(&self) -> String {
        Self::env_model(self.balanced_model.as_ref(), Self::DEFAULT_BALANCED_MODEL)
    }

    pub fn reasoning_model(&self) -> String {
        Self::env_model(self.reasoning_model.as_ref(), Self::DEFAULT_REASONING_MODEL)
    }

    /// The models asked after the tier's own one failed, in this order. A blank variable reads as unset, so only the
    /// word `none` can say that there is no fallback.
    pub fn fallback_models(&self) -> Vec<String> {
        let Some(models) = &self.chat_models else {
            return vec![self.fast_model()];
        };
        models
            .iter()
            .map(|model| model.trim())
            .filter(|model| !model.is_empty() && !model.eq_ignore_ascii_case("none"))
            .map(str::to_string)
            .collect()
    }

    pub fn embedding_model(&self) -> String {
        self.embedding_model
            .as_deref()
            .map(str::trim)
            .filter(|model| !model.is_empty())
            .unwrap_or(Self::DEFAULT_EMBEDDING_MODEL)
            .to_string()
    }

    pub fn is_configured(&self) -> bool {
        self.paid_services && self.api_key.as_deref().is_some_and(|key| !key.trim().is_empty())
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

    /// Scheduled party-name & custom-term watchlist import (#217). Off by default while DJEN commercial terms remain
    /// tracked under #81.
    #[env("DJEN_WATCHLIST_ENABLED", default = false)]
    pub watchlist_enabled: bool,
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

/// Limits of one conflict check (ADR 0025). A check that hits one says that it is incomplete. The time is the guard of
/// daily work; the rows only stop a firm of a size that nobody planned for.
#[derive(Clone, Section)]
pub struct CrmConflicts {
    /// Rows read from one source, for example the opposing parties of all cases. Each source counts for itself.
    #[env("CRM_CONFLICT_MAX_ROWS", default = 200_000)]
    pub max_rows: i64,

    /// The check runs under the lock of the firm: other intakes wait as long as it does.
    #[env("CRM_CONFLICT_TIME_LIMIT_MS", default = 5_000)]
    pub time_limit_ms: u64,
}

/// Meta WhatsApp Business Platform (Cloud API) configuration (ADR 0057, ADR 0060).
#[derive(Clone, Section)]
pub struct Whatsapp {
    /// Transport mode (`fake` in tests/local dev, `meta` for live Cloud API).
    #[env("WHATSAPP_PROVIDER", default = "fake")]
    pub provider: String,

    /// Single platform Meta App Secret used to verify `X-Hub-Signature-256` on `POST /webhooks/whatsapp`.
    #[env("WHATSAPP_APP_SECRET")]
    pub app_secret: Option<String>,

    /// Optional fallback verification token for `GET /webhooks/whatsapp` when no firm connection matches.
    #[env("WHATSAPP_VERIFY_TOKEN")]
    pub verify_token: Option<String>,

    /// Graph API base URL (versioned endpoint). Meta ends every version: when this default changes, change the table of
    /// end dates in `deploy/server/check-env.sh` and `docs/deploy.md` too.
    #[env("WHATSAPP_GRAPH_BASE_URL", default = "https://graph.facebook.com/v25.0")]
    pub graph_base_url: String,
}

impl Whatsapp {
    pub fn is_meta_provider(&self) -> bool {
        self.provider.trim().eq_ignore_ascii_case("meta")
    }
}

/// Hosted electronic-signature provider (#67, ADR 0068). Without `ZAPSIGN_API_TOKEN` the feature is disabled and the
/// Assinaturas page says so. The token is never logged or rendered.
#[derive(Clone, Section)]
pub struct Signatures {
    #[env("ZAPSIGN_API_TOKEN")]
    pub zapsign_api_token: Option<String>,

    #[env("ZAPSIGN_BASE_URL", default = "https://api.zapsign.com.br")]
    pub zapsign_base_url: String,

    /// Public origin used to build the per-request callback URL (`/webhooks/assinaturas/zapsign`).
    #[env("APP_URL", default = "http://localhost:8000")]
    pub app_url: String,
}

impl Signatures {
    pub fn is_configured(&self) -> bool {
        self.zapsign_api_token
            .as_deref()
            .is_some_and(|token| !token.trim().is_empty())
    }
}

/// The `actaz-pdf` Worker, which draws every PDF (#440, ADR 0088). Without both settings, invoices and drafts cannot be
/// made as PDF and the user is told so. Deliberately no `Debug`: the token is never logged or rendered.
#[derive(Clone, Section)]
pub struct Pdf {
    #[env("PDF_SERVICE_URL")]
    pub url: Option<String>,

    #[env("PDF_SERVICE_TOKEN")]
    pub token: Option<String>,
}

/// Court-movement aggregator (#70, ADR 0073). Without `JUDIT_API_KEY` process monitoring is disabled and the pages say
/// "monitoramento não configurado". Deliberately no `Debug`: the key is never logged or rendered.
#[derive(Clone, Section)]
pub struct ProcessMonitoring {
    #[env("JUDIT_API_KEY")]
    pub judit_api_key: Option<String>,

    #[env("JUDIT_REQUESTS_BASE_URL", default = "https://requests.prod.judit.io")]
    pub judit_base_url: String,
}

impl ProcessMonitoring {
    pub fn is_configured(&self) -> bool {
        self.judit_api_key.as_deref().is_some_and(|key| !key.trim().is_empty())
    }
}

/// Official STF/STJ legal-authority corpus refresh (#215, ADR 0080). Off by default until terms-of-use verification
/// completes in #81; never performs live network requests in tests.
#[derive(Clone, Debug, Section)]
pub struct LegalAuthorities {
    #[env("LEGAL_AUTHORITIES_SYNC_ENABLED", default = false)]
    pub sync_enabled: bool,
}

/// Official Brazilian federal legislation corpus refresh (#216, ADR 0081). Off by default; never performs live
/// network requests in tests.
#[derive(Clone, Debug, Section)]
pub struct FederalLegislation {
    #[env("FEDERAL_LEGISLATION_SYNC_ENABLED", default = false)]
    pub sync_enabled: bool,
}

/// Versioned Brazilian legal workflows in the ERP AI assistant (#218). Off by default until attorney review completes.
#[derive(Clone, Debug, Section)]
pub struct LegalWorkflows {
    #[env("LEGAL_WORKFLOWS_ENABLED", default = false)]
    pub enabled: bool,
}

/// Optional extra allowed `Origin` values (comma-separated `scheme://host[:port]`) for `POST /mcp` (#397, ADR 0084).
#[derive(Clone, Debug, Section)]
pub struct McpServer {
    #[env("MCP_ALLOWED_ORIGINS", default = "")]
    pub allowed_origins: String,
}
