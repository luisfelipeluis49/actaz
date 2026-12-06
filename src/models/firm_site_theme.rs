use laravel::auth::policy;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::models::{Firm, FirmPolicy, FirmUser, User};

#[model]
pub struct FirmSiteTheme {
    pub id: i64,
    pub firm_id: i64,
    #[default]
    pub palette_key: String,
    #[default]
    pub primary_color: String,
    #[default]
    pub primary_deep_color: String,
    #[default]
    pub accent_color: String,
    #[default]
    pub accent_on_primary_color: String,
    #[default]
    pub surface_color: String,
    #[default]
    pub text_color: String,
    #[default]
    pub text_strong_color: String,
    #[default]
    pub field_color: String,
    #[default]
    pub muted_color: String,
    #[default]
    pub font_pair_key: String,
    pub logo_path: Option<String>,
    pub logo_mime_type: Option<String>,
    pub logo_width: Option<i32>,
    pub logo_height: Option<i32>,
    pub favicon_path: Option<String>,
    pub favicon_mime_type: Option<String>,
    #[default]
    pub revision: i64,
    pub updated_by: Option<i64>,
    pub updated_on: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct FirmSiteThemePolicy;

#[policy]
impl FirmSiteThemePolicy {
    pub async fn manage(user: &User, firm: &Firm) -> bool {
        let Ok(Some(member)) = FirmUser::active_in_firm(user.id, firm.id).await else {
            return false;
        };
        FirmPolicy::site_identity_administrator(&member).await.unwrap_or(false)
    }
}

#[factory(FirmSiteTheme)]
pub struct FirmSiteThemeFactory;

impl FirmSiteThemeFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<FirmSiteTheme> {
        create!(FirmSiteTheme {
            firm_id: 0,
            palette_key: "default".to_owned(),
            primary_color: "#1e2e45".to_owned(),
            primary_deep_color: "#172435".to_owned(),
            accent_color: "#9a9162".to_owned(),
            accent_on_primary_color: "#9e9566".to_owned(),
            surface_color: "#e8e9e1".to_owned(),
            text_color: "#3a3a38".to_owned(),
            text_strong_color: "#1a1a1a".to_owned(),
            field_color: "#022a3a".to_owned(),
            muted_color: "#777777".to_owned(),
            font_pair_key: "dm_serif_dm_sans".to_owned(),
        })
    }
}
