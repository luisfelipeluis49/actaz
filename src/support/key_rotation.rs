//! Re-encryption after a change of `APP_KEY` (`sealed:rotate-keys`, ADR 0014).
//!
//! The rotation selects the stored text of a column, not `Encrypted<T>`: that type fails while the row is read, so one
//! value that no key opens would stop the whole command (#519). Such a value is skipped here, stays as it is and is
//! counted by table and record. Its content never leaves this file.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Display;

use laravel::crypt::{self, Encrypter};
use laravel::db::Transaction;

tokio::task_local! {
    static SKIPPED: RefCell<BTreeMap<&'static str, SkippedValues>>;
}

/// The values of one table that no key opens. One record can hold more than one of them.
#[derive(Default)]
pub struct SkippedValues {
    pub values: u64,
    /// With the length first, so that numbers come in their own order.
    ids: BTreeSet<(usize, String)>,
}

impl SkippedValues {
    pub fn ids(&self) -> impl ExactSizeIterator<Item = &str> {
        self.ids.iter().map(|(_, id)| id.as_str())
    }
}

/// Runs a rotation to its end and gives back what it had to skip, by table.
pub async fn skipping_unreadable<T>(
    rotation: impl Future<Output = laravel::Result<T>>,
) -> laravel::Result<(T, BTreeMap<&'static str, SkippedValues>)> {
    SKIPPED
        .scope(RefCell::default(), async {
            let result = rotation.await?;
            Ok((result, SKIPPED.with(RefCell::take)))
        })
        .await
}

/// Counts a value that cannot be read. Outside of [`skipping_unreadable`] nobody would hear of it, so there it fails.
pub fn skip(table: &'static str, id: impl Display) -> laravel::Result<()> {
    let id = id.to_string();
    let counted = SKIPPED.try_with(|skipped| {
        let mut skipped = skipped.borrow_mut();
        let entry = skipped.entry(table).or_default();
        entry.values += 1;
        entry.ids.insert((id.len(), id.clone()));
    });
    counted.map_err(|_| laravel::Error::msg(format!("{table} {id}: no key of the application opens a stored value")))
}

/// A stored value in plain text, and whether it must be encrypted again.
pub struct Opened {
    pub text: String,
    pub stale: bool,
}

/// `None` for an empty column and for a value that no key opens, which is then counted.
pub fn open(table: &'static str, id: impl Display, stored: Option<&str>) -> laravel::Result<Option<Opened>> {
    let Some(stored) = stored else {
        return Ok(None);
    };
    let encrypter = Encrypter::from_config(&laravel::config().app)?;
    let current_only = Encrypter::new(encrypter.key(), encrypter.cipher())?;
    if let Ok(text) = current_only.decrypt_string(stored) {
        return Ok(Some(Opened { text, stale: false }));
    }
    let Ok(text) = encrypter.decrypt_string(stored) else {
        skip(table, id)?;
        return Ok(None);
    };
    Ok(Some(Opened { text, stale: true }))
}

/// The value under the current key when it was under a previous one. `None` means: leave the column as it is.
pub fn rewrap(table: &'static str, id: impl Display, stored: Option<&str>) -> laravel::Result<Option<String>> {
    open(table, id, stored)?
        .filter(|opened| opened.stale)
        .map(|opened| crypt::encrypt_string(&opened.text))
        .transpose()
}

/// Rotates one column. `select` gives `(id, firm_id, value)` and `update` takes `(value, firm_id, id)`. Returns how
/// many rows changed.
pub async fn rotate_column(
    tx: &mut Transaction<'_>,
    table: &'static str,
    select: &'static str,
    update: &'static str,
) -> laravel::Result<u64> {
    let rows = tx.query(select).select_as::<(i64, i64, Option<String>)>().await?;
    rotate_rows(tx, table, update, rows).await
}

/// [`rotate_column`] for a large table: `select` takes the last ID (`WHERE id > $1 ORDER BY id LIMIT 100`).
pub async fn rotate_column_in_batches(
    tx: &mut Transaction<'_>,
    table: &'static str,
    select: &'static str,
    update: &'static str,
) -> laravel::Result<u64> {
    let mut after_id = 0;
    let mut rotated = 0;
    loop {
        let rows = tx
            .query(select)
            .bind(after_id)
            .select_as::<(i64, i64, Option<String>)>()
            .await?;
        let Some(last) = rows.last() else {
            return Ok(rotated);
        };
        after_id = last.0;
        rotated += rotate_rows(tx, table, update, rows).await?;
    }
}

async fn rotate_rows(
    tx: &mut Transaction<'_>,
    table: &'static str,
    update: &'static str,
    rows: Vec<(i64, i64, Option<String>)>,
) -> laravel::Result<u64> {
    let mut rotated = 0;
    for (id, firm_id, stored) in rows {
        let Some(value) = rewrap(table, id, stored.as_deref())? else {
            continue;
        };
        tx.query(update).bind(value).bind(firm_id).bind(id).update().await?;
        rotated += 1;
    }
    Ok(rotated)
}

/// Two columns of one row, for a table of any size: `select` takes the last ID and gives `(id, firm_id, first, second)`,
/// `update` takes `(first, second, firm_id, id)` with `NULL` for a column that stays as it is. Returns how many rows
/// changed.
pub async fn rotate_pairs_in_batches(
    tx: &mut Transaction<'_>,
    table: &'static str,
    select: &'static str,
    update: &'static str,
) -> laravel::Result<u64> {
    let mut after_id = 0;
    let mut rotated = 0;
    loop {
        let rows = tx
            .query(select)
            .bind(after_id)
            .select_as::<(i64, i64, Option<String>, Option<String>)>()
            .await?;
        if rows.is_empty() {
            return Ok(rotated);
        }
        for (id, firm_id, first, second) in rows {
            after_id = id;
            let first = rewrap(table, id, first.as_deref())?;
            let second = rewrap(table, id, second.as_deref())?;
            if first.is_none() && second.is_none() {
                continue;
            }
            tx.query(update)
                .bind(first)
                .bind(second)
                .bind(firm_id)
                .bind(id)
                .update()
                .await?;
            rotated += 1;
        }
    }
}
