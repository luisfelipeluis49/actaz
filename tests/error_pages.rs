//! An error reaches the person as a page in Portuguese with a way back (#519), not as the framework's bare text:
//! the Inertia `Error` page once the web middleware runs, and the views of `resources/views/errors` before it.

use laravel::testing::prelude::*;

use crate::common::inertia::asset_version;
use crate::common::members::seeded_user;

#[laravel::test]
async fn refused_and_unknown_pages_render_the_error_page(app: Application) -> laravel::Result<()> {
    let lawyer = seeded_user("supervisionado@gammarogoncalves.com.br").await?;
    let version = asset_version(&app).await;
    for (path, status) in [("/adm/users", 403), ("/erp/nao-existe", 404)] {
        let response = app
            .get(path)
            .header("x-inertia", "true")
            .header("x-inertia-version", &version)
            .acting_as(&lawyer)
            .await;
        response.assert_status(status);
        let page = response.json();
        assert_eq!(page["component"], "Error", "{path}");
        assert_eq!(page["props"]["error"]["status"], status, "{path}");
    }
    Ok(())
}

/// The body limit is checked while routing, before the web middleware, so this page is a view.
#[laravel::test]
async fn a_body_over_the_limit_answers_in_portuguese(app: Application) -> laravel::Result<()> {
    let body = "a".repeat(17 * 1024 * 1024);
    let response = app.post("/erp/juridico/documentos").body(body).await;
    response.assert_status(413);
    response.assert_see("Arquivo grande demais");
    Ok(())
}
