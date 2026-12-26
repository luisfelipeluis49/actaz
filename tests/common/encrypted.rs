//! Encrypted columns in tests: what they hold, and a value under a key that nobody has (#519).

use app::models::User;
use app::support::lenient_encrypted::LenientEncrypted;
use laravel::crypt::{Cipher, Encrypter};
use laravel::db::{self, AssertSqlSafe};
use laravel::testing::prelude::*;

pub const PLACEHOLDER: &str = "Texto ilegível: fale com o suporte";
pub const NOT_READABLE: &str = "Este dado está guardado, mas não pôde ser lido.";

/// What the column holds; it must be readable. `None` for NULL.
pub fn plain<T>(value: &LenientEncrypted<T>) -> Option<&T> {
    value.read("test", 0).expect("a readable value")
}

/// The text of a column that must hold one.
pub fn text(value: &LenientEncrypted<String>) -> &str {
    plain(value).expect("a text")
}

/// A text under a lost key. Another one for each call, like every real one.
pub fn lost() -> laravel::Result<String> {
    Ok(Encrypter::new("test-only-key-that-nobody-has-!!", Cipher::Aes256Cbc)?.encrypt_string("segredo perdido")?)
}

/// Puts one column of one record under a lost key and gives the bytes that are there now.
pub async fn lose(table: &str, column: &str, id: i64) -> laravel::Result<String> {
    let lost = lost()?;
    let sql = format!("UPDATE {table} SET {column} = $1 WHERE id = $2");
    // Some records may never change: only a key can be lost.
    let triggers = |state: &str| AssertSqlSafe(format!("ALTER TABLE {table} {state} TRIGGER USER"));
    let changed = db::transaction(async |tx| {
        // PostgreSQL refuses to change a table while a check of it still waits for the end of the transaction.
        tx.query("SET CONSTRAINTS ALL IMMEDIATE").statement().await?;
        tx.query(triggers("DISABLE")).statement().await?;
        let changed = tx
            .query(AssertSqlSafe(sql.clone()))
            .bind(&lost)
            .bind(id)
            .update()
            .await?;
        tx.query(triggers("ENABLE")).statement().await?;
        tx.query("SET CONSTRAINTS ALL DEFERRED").statement().await?;
        Ok(changed)
    })
    .await?;
    assert_eq!(changed, 1, "{table} {id}");
    Ok(lost)
}

/// The bytes of the column as they are in the database.
pub async fn stored(table: &str, column: &str, id: i64) -> laravel::Result<Option<String>> {
    let sql = format!("SELECT {column} FROM {table} WHERE id = $1");
    let value = db::transaction(async |tx| {
        tx.query(AssertSqlSafe(sql.clone()))
            .bind(id)
            .scalar::<Option<String>>()
            .await
    })
    .await?;
    Ok(value.flatten())
}

/// The page opens although one text is lost: it says so there, and it still has the `healthy` one.
pub async fn assert_opens(app: &Application, user: &User, path: &str, healthy: &str) {
    let page = app.get(path).acting_as(user).await;
    page.assert_ok();
    let text = page.text();
    assert!(text.contains(PLACEHOLDER), "{path} says that a text cannot be read");
    assert!(text.contains(healthy), "{path} still has {healthy:?}");
}
