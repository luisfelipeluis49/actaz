//! Every way a signed-in session ends, with the real default driver (#472, ADR 0062).
//!
//! These tests sign in through `/login`. `acting_as` would hand the user to the route without any session.

use std::sync::{Arc, LazyLock, Mutex};

use app::models::{Firm, FirmUser, User};
use laravel::db;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use tokio::sync::Notify;

mod defaults;
mod late_page;
mod limits;
mod logout;
mod member;
mod no_access;
mod pending_code;
mod security_settings;
mod site_files;

const EMAIL: &str = "autonomo@gammarogoncalves.com.br";
/// A page of the test application that waits in the middle of its work, see [`Pause`].
const SLOW_PAGE: &str = "/teste/pagina-lenta";
/// The same page under the client portal, where the staff checks do not apply.
const SLOW_PORTAL_PAGE: &str = "/portal/teste-pagina-lenta";

/// Holds [`SLOW_PAGE`] after the session was read and the user was loaded, until the test lets it finish.
#[derive(Default)]
struct Pause {
    started: Notify,
    go: Notify,
}

/// The pause of the test that runs in this thread's application, by the text of the `x-pausa` header.
static PAUSES: LazyLock<Mutex<std::collections::HashMap<String, Arc<Pause>>>> = LazyLock::new(Mutex::default);

async fn slow_page(user: laravel::auth::Authenticated<User>, request: Request) -> String {
    let name = request.header("x-pausa").expect("x-pausa header").to_owned();
    let pause = Arc::clone(&PAUSES.lock().expect("not poisoned")[&name]);
    pause.started.notify_one();
    pause.go.notified().await;
    user.email.clone()
}

fn app_with_driver(driver: &'static str) -> Application {
    app::testing::configure()
        .with_env("SESSION_DRIVER", driver)
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get(SLOW_PAGE, slow_page);
                route.get(SLOW_PORTAL_PAGE, slow_page);
            });
        })
        .create()
}

/// An empty `SESSION_DRIVER` counts as not set, so this application uses what ActaZ uses by default.
fn default_sessions() -> Application {
    app_with_driver("")
}

async fn user() -> laravel::Result<User> {
    User::query().filter(User::email.eq(EMAIL)).first_or_fail().await
}

async fn sign_in(app: &Application, remember: bool) -> TestResponse {
    let response = app
        .post("/login")
        .json(json!({ "email": EMAIL, "password": "password", "remember": remember }))
        .await;
    response.assert_redirect_to("/erp");
    response
}

/// A second firm for the user, with the profile of the first one. The first one stays the firm they work in.
async fn join_another_firm(user_id: i64) -> laravel::Result<FirmUser> {
    let first = FirmUser::active_for_user(user_id).await?.expect("active membership");
    let firm = create!(Firm::factory() {}).await?;
    create!(FirmUser {
        firm_id: firm.id,
        user_id,
        profile_id: first.profile_id,
        active: true,
        status: "ativo".to_string(),
    })
    .await
}

fn session_cookie(app: &Application) -> String {
    app.config().session.cookie.clone()
}

/// The cookies of a browser whose session ended but which still has "remember me".
async fn only_remember_cookie(app: &Application, login: &TestResponse, path: &str) -> TestResponse {
    app.get(path)
        .with_cookies_from(login)
        .cookie(&session_cookie(app), "")
        .await
}

async fn assert_signed_in(app: &Application, cookies: &TestResponse) {
    app.get("/erp").with_cookies_from(cookies).await.assert_ok();
}

/// A page goes to the login, a JSON request gets 401.
async fn assert_signed_out(app: &Application, cookies: &TestResponse) {
    app.get("/erp")
        .with_cookies_from(cookies)
        .await
        .assert_redirect_to("/login");
    app.get("/erp")
        .with_cookies_from(cookies)
        .header("accept", "application/json")
        .await
        .assert_status(401);
}

async fn stored_sessions(user_id: i64) -> laravel::Result<i64> {
    let count = db::query!("SELECT count(*) FROM sessions WHERE user_id = {user_id}")
        .scalar::<i64>()
        .await?;
    Ok(count.unwrap_or(0))
}
