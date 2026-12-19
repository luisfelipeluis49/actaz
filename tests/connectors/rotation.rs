use app::models::connector::{PROVIDER_MICROSOFT_365, STATUS_CONNECTED};
use app::services::connectors::oauth;
use laravel::crypt;
use laravel::db;
use laravel::testing::prelude::*;

use super::{Fixture, setup_fixture};

const ROTATION_OLD_KEY: &str = "test-only-old-key-for-connector!";
const ROTATION_NEW_KEY: &str = "test-only-new-key-for-connector!";

fn app_with_previous_key() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_KEY", ROTATION_NEW_KEY)
        .with_env("APP_PREVIOUS_KEYS", ROTATION_OLD_KEY)
        .create()
}

/// Inserts a connection and an OAuth state whose secrets are encrypted with the old key.
async fn seed_old_key_rows(fx: &Fixture) -> laravel::Result<()> {
    let old_enc = crypt::Encrypter::new(ROTATION_OLD_KEY.as_bytes(), crypt::Cipher::Aes256Cbc)?;
    let old_access = old_enc.encrypt_string("tok-rotate")?;
    let old_refresh = old_enc.encrypt_string("ref-rotate")?;
    let old_verifier = old_enc.encrypt_string("ver-rotate")?;
    let future = laravel::now().timestamp() + std::time::Duration::from_secs(3600);
    let state_hash = oauth::hash_token("state-rotate");
    let sess_hash = oauth::hash_token("sess-rotate");

    db::query!(
        "INSERT INTO connector_connections (firm_id, user_id, provider, status, access_token_encrypted, refresh_token_encrypted, expires_at, scopes)
         VALUES ({fx.firm_a.id}, {fx.lawyer_a.id}, {PROVIDER_MICROSOFT_365}, {STATUS_CONNECTED}, {old_access}, {old_refresh}, {future}, 'Files.Read.All')"
    )
    .statement()
    .await?;
    db::query!(
        "INSERT INTO connector_oauth_states (firm_id, user_id, provider, session_id_hash, state_hash, code_verifier_encrypted, expires_at)
         VALUES ({fx.firm_a.id}, {fx.lawyer_a.id}, {PROVIDER_MICROSOFT_365}, {sess_hash}, {state_hash}, {old_verifier}, {future})"
    )
    .statement()
    .await?;
    Ok(())
}

#[laravel::test(app = app_with_previous_key)]
async fn sealed_rotate_keys_rewrites_connector_tokens_and_states(app: Application) -> laravel::Result<()> {
    let fx = setup_fixture().await?;
    seed_old_key_rows(&fx).await?;

    app.command("sealed:rotate-keys").await.assert_successful();

    let new_enc = crypt::Encrypter::new(ROTATION_NEW_KEY.as_bytes(), crypt::Cipher::Aes256Cbc)?;
    let raw_access: String = db::query!(
        "SELECT access_token_encrypted FROM connector_connections WHERE firm_id = {fx.firm_a.id} AND user_id = {fx.lawyer_a.id}"
    )
    .scalar()
    .await?
    .expect("raw access");
    let raw_state: String =
        db::query!("SELECT code_verifier_encrypted FROM connector_oauth_states WHERE firm_id = {fx.firm_a.id}")
            .scalar()
            .await?
            .expect("raw state");
    assert_eq!(new_enc.decrypt_string(&raw_access)?, "tok-rotate");
    assert_eq!(new_enc.decrypt_string(&raw_state)?, "ver-rotate");

    Ok(())
}
