//! What a test that sends an Inertia request by hand needs besides `x-inertia: true`.

use laravel::Application;
use laravel::testing::MakesHttpRequests;

/// The asset version the app has now, for the `x-inertia-version` header.
///
/// Without it an Inertia `GET` gets `409 Conflict` as soon as `public/build` exists.
/// The app is asked for the version the way the browser learns it: a `GET` with
/// another version is answered with `409` and the current one, which is empty
/// when there is no build.
pub async fn asset_version(app: &Application) -> String {
    let reload = Box::pin(
        app.get("/login")
            .header("x-inertia", "true")
            .header("x-inertia-version", "not-a-build")
            .into_future(),
    )
    .await;
    reload.assert_status(409);
    reload.header("x-inertia-version").unwrap_or_default().to_string()
}
