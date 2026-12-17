use app::models::{Firm, Profile, User};
use laravel::testing::prelude::*;

/// An app with a synthetic Gemini key and paid services on, so AI paths run offline.
pub fn app_with_gemini() -> Application {
    app::testing::configure()
        .with_env("GEMINI_API_KEY", "synthetic-test-key")
        .with_env("GEMINI_PAID_SERVICES", "true")
        .create()
}

/// An app with the AI gate off: no key and paid services disabled.
pub fn app_with_ai_disabled() -> Application {
    app::testing::configure()
        .with_env("GEMINI_API_KEY", "")
        .with_env("GEMINI_PAID_SERVICES", "false")
        .create()
}

/// The seeded firm, its administrator and the administrator profile.
pub async fn setup_firm_and_admin() -> laravel::Result<(Firm, User, Profile)> {
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm");
    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first()
        .await?
        .expect("admin profile");
    let admin = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("seeded admin");
    Ok((firm, admin, admin_profile))
}
