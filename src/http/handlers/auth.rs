use laravel::auth::Auth;
use laravel::db;
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::{ValidRequest, invalid};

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

pub async fn login(auth: Auth<User>, input: ValidRequest<LoginInput>) -> laravel::Result<Redirect> {
    let Some(user) = auth.validate(&input.email, &input.password).await? else {
        invalid!(email => "Essas credenciais não correspondem aos nossos registros.");
    };

    if user.deleted_at.is_some() {
        invalid!(email => "Sua conta está suspensa ou foi removida do escritório.");
    }

    let Some(membership) = FirmUser::active_for_user(user.id).await? else {
        invalid!(email => "Sua conta está suspensa, removida ou aguardando aceite do convite.");
    };

    auth.login(&user).remember(input.remember.unwrap_or(false)).await?;
    if let Ok(session) = input.request().session() {
        session.put("current_firm_id", membership.firm_id);
    }

    let now = laravel::now();
    let membership_id = membership.id;
    let _ = db::query!("UPDATE firm_user SET last_accessed_at = {now} WHERE id = {membership_id} AND status = 'ativo'")
        .update()
        .await;

    UserLoggedIn {
        firm_id: Some(membership.firm_id),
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
