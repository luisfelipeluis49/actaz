use laravel::inertia::{self, Props, props};
use laravel::prelude::*;

use crate::models::{FirmUser, Profile, User};

pub struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        let user = request.user::<User>().await.ok().flatten();
        let now = laravel::now();
        let membership = match &user {
            Some(user) => FirmUser::active_for_user(user.id).await?,
            None => None,
        };
        let (permissions, can_receive_follow_ups) = match membership {
            Some(membership) => {
                let profile = Profile::find_or_fail(membership.profile_id).await?;
                (
                    membership.permission_keys().await?,
                    matches!(profile.name.as_str(), "Administrator" | "AutonomousLawyer"),
                )
            }
            None => (Vec::new(), false),
        };
        let copyright_year = now.in_tz("America/Sao_Paulo").unwrap_or(now).year();

        Ok(props! {
            copyrightYear => copyright_year,
            name => laravel::config().app.name.clone(),
            status => request.session().ok().and_then(|session| session.get::<String>("status")),
            auth => props! {
                user => user,
                permissions => permissions,
                can_receive_follow_ups => can_receive_follow_ups,
            },
        })
    }

    fn error_page(&self) -> Option<&str> {
        Some("Error")
    }
}
