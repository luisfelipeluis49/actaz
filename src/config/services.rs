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
}

impl Gemini {
    /// Models tried in order when `GEMINI_CHAT_MODELS` is not set.
    pub const DEFAULT_CHAT_MODELS: &[&str] = &["gemini-3.5-flash-lite", "gemini-3.5-flash"];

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

/// DJEN publication import (#27, ADR 0013). Off by default until the API terms are legally reviewed (#81).
#[derive(Clone, Section)]
pub struct Djen {
    /// Enables the scheduled import (`DJEN_IMPORT_ENABLED=true`).
    #[env("DJEN_IMPORT_ENABLED", default = false)]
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

    /// Daily caderno reconciliation (#89), on top of `DJEN_IMPORT_ENABLED`. Downloads whole cadernos (up to about
    /// 130 MB a day for TJSP), so it is off by default.
    #[env("DJEN_CADERNO_ENABLED", default = false)]
    pub caderno_enabled: bool,
}
