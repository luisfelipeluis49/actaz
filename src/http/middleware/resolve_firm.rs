use crate::models::{Firm, FirmUser, User};

pub struct FirmContext {
    pub firm: Firm,
    pub membership: FirmUser,
}

impl FirmContext {
    pub async fn resolve_for_user(user: &User) -> laravel::Result<Self> {
        let Some(membership) = FirmUser::active_for_user(user.id).await? else {
            return Err(laravel::abort(403));
        };

        let firm = Firm::find_or_fail(membership.firm_id).await?;

        Ok(Self { firm, membership })
    }
}

pub async fn resolve_public_firm(host: Option<&str>) -> laravel::Result<Option<Firm>> {
    if let Some(host_header) = host {
        let domain = host_header.split(':').next().unwrap_or(host_header);
        if let Some(firm) = Firm::query().filter(Firm::domain.eq(domain)).first().await? {
            return Ok(Some(firm));
        }
    }

    let fallback_slug = std::env::var("ACTAZ_DEFAULT_FIRM_SLUG").unwrap_or_else(|_| "gammaro-goncalves".into());

    Firm::query().filter(Firm::slug.eq(fallback_slug)).first().await
}
