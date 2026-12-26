//! A token that no key opens is no token (#519): the person connects again, and the page says so.

use super::*;
use crate::common::encrypted::lose;

#[laravel::test(app = app_with_ms)]
async fn lost_tokens_ask_for_a_new_connection(app: Application) -> laravel::Result<()> {
    let mut fx = setup_fixture().await?;
    enable_ms_for_firm(&mut fx.firm_a, &fx.admin_a).await?;
    insert_ms_connection(&fx, "tok", "ref").await?;
    let id = laravel::db::query!("SELECT id FROM connector_connections WHERE firm_id = {fx.firm_a.id}")
        .scalar::<i64>()
        .await?
        .expect("connection");
    lose("connector_connections", "access_token_encrypted", id).await?;
    lose("connector_connections", "refresh_token_encrypted", id).await?;

    let page = app.get("/erp/juridico/arquivos-externos").acting_as(&fx.lawyer_a).await;
    page.assert_ok();
    assert!(page.text().contains("reconnect_required"), "{}", page.text());
    Ok(())
}
