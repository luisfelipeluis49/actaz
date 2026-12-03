use laravel::inertia::{self, Props, props};
use laravel::prelude::*;

use crate::models::{FirmUser, User};

pub struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        let user = request.user::<User>().await.ok().flatten();
        let now = laravel::now();
        let permissions = match &user {
            Some(user) => FirmUser::permission_keys(user.id).await?,
            None => Vec::new(),
        };
        let copyright_year = now.in_tz("America/Sao_Paulo").unwrap_or(now).year();

        Ok(props! {
            copyrightYear => copyright_year,
            name => laravel::config().app.name.clone(),
            status => request.session().ok().and_then(|session| session.get::<String>("status")),
            auth => props! {
                user => user,
                permissions => permissions,
            },
        })
    }

    fn error_page(&self) -> Option<&str> {
        Some("Error")
    }
}
