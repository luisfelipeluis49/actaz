use laravel::inertia::{self, Props, props};
use laravel::prelude::*;

use serde_json::{Value, json};

use crate::models::{Firm, FirmPolicy, FirmUser, Profile, User};

pub struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        let user = request.user::<User>().await.ok().flatten();
        let now = laravel::now();
        let membership = match &user {
            Some(user) => FirmUser::active_for_user(user.id).await?,
            None => None,
        };
        let (permissions, can_receive_follow_ups, is_administrator) = match &membership {
            Some(membership) => {
                let profile = Profile::find_or_fail(membership.profile_id).await?;
                (
                    membership.permission_keys().await?,
                    matches!(profile.name.as_str(), "Administrator" | "AutonomousLawyer"),
                    profile.name == "Administrator",
                )
            }
            None => (Vec::new(), false, false),
        };
        let site_identity = match &membership {
            Some(member)
                if request.path() == "/erp"
                    || request.path().starts_with("/erp/")
                    || request.path().starts_with("/adm/") =>
            {
                site_identity_checklist(member).await?
            }
            _ => Value::Null,
        };
        let copyright_year = now.in_tz("America/Sao_Paulo").unwrap_or(now).year();

        Ok(props! {
            siteIdentity => site_identity,
            copyrightYear => copyright_year,
            name => laravel::config().app.name.clone(),
            status => request.session().ok().and_then(|session| session.get::<String>("status")),
            auth => props! {
                user => user,
                permissions => permissions,
                can_receive_follow_ups => can_receive_follow_ups,
                is_administrator => is_administrator,
            },
        })
    }

    fn error_page(&self) -> Option<&str> {
        Some("Error")
    }
}

async fn site_identity_checklist(member: &FirmUser) -> laravel::Result<Value> {
    if !FirmPolicy::site_identity_administrator(member).await? {
        return Ok(Value::Null);
    }
    let firm = Firm::find_or_fail(member.firm_id).await?;
    let missing = firm.public_site_identity.unwrap_or_default().missing();
    Ok(json!({ "missing": missing }))
}
