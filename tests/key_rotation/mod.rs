//! `sealed:rotate-keys` (#519): what it cannot finish, how that is reported and accepted, and tables without a test of
//! their own. A value that no key opens is in `unreadable_key_rotation`.

use app::models::FirmUser;
use laravel::crypt::{Cipher, Encrypter};
use laravel::testing::prelude::*;

use crate::common::members::seeded_firm;

mod faults;
mod losses;
mod pages;
mod schema;
mod tables;

const PREVIOUS_KEY: &str = "test-only-old-key-for-the-faults";
const LOST_KEY: &str = "test-only-key-that-nobody-has-!!";

fn app_with_previous_key() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", PREVIOUS_KEY)
        .create()
}

fn previous(text: &str) -> laravel::Result<String> {
    Ok(Encrypter::new(PREVIOUS_KEY, Cipher::Aes256Cbc)?.encrypt_string(text)?)
}

fn lost() -> laravel::Result<String> {
    Ok(Encrypter::new(LOST_KEY, Cipher::Aes256Cbc)?.encrypt_string("Texto perdido")?)
}

async fn member() -> laravel::Result<FirmUser> {
    let firm = seeded_firm().await?;
    FirmUser::query()
        .filter(FirmUser::firm_id.eq(firm.id))
        .first_or_fail()
        .await
}
