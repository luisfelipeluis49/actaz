use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::events::UserLoggedIn;
use crate::http::handlers::erp;
use crate::models::{FirmUser, User};

#[laravel::input]
#[validate(anyone)]
pub struct LoginInput {
    #[validate(required, email)]
    pub email: String,
    #[validate(required)]
    pub password: Password,
    pub remember: Option<bool>,
}

#[laravel::auth::page(login)]
pub async fn show_login() -> Page {
    inertia::render("Auth/Login", props! {}).without_ssr()
}

pub async fn login(auth: Auth<User>, Valid(input): Valid<LoginInput>) -> laravel::Result<Redirect> {
    let user = auth
        .attempt(&input.email, &input.password)
        .remember(input.remember.unwrap_or(false))
        .await?;

    let firm_id = FirmUser::active_for_user(user.id)
        .await?
        .map(|membership| membership.firm_id);

    UserLoggedIn {
        firm_id,
        user_id: user.id,
        email: user.email,
    }
    .dispatch()
    .await?;

    Ok(Redirect::intended(erp::dashboard, ()))
}

pub async fn logout(auth: Auth<User>) -> laravel::Result<Redirect> {
    auth.logout().await?;
    inertia::clear_history()?;

    Ok(Redirect::to("/login"))
}
