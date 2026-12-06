use laravel::config::Section;
use laravel::config::app::Environment;

#[derive(Section)]
pub struct Site {
    #[env("APP_ENV", default = Environment::Production)]
    environment: Environment,
    #[env("ACTAZ_DEFAULT_FIRM_SLUG", default = "gammaro-goncalves")]
    default_firm_slug: String,
}

impl Site {
    pub fn uses_fake_payment_provider(&self) -> bool {
        matches!(self.environment, Environment::Local | Environment::Testing)
    }

    pub fn development_fallback_slug(&self) -> Option<&str> {
        matches!(self.environment, Environment::Local | Environment::Testing).then_some(&self.default_firm_slug)
    }
}
