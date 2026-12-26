//! An encrypted column that never fails while its row is read (#519, ADR 0014).
//!
//! `Encrypted<T>` fails the whole query when no key opens one stored value: one damaged text takes a list away from
//! everybody. [`LenientEncrypted<T>`] keeps such a value as it is stored and makes the caller decide: [`read`] gives
//! `Err(Unreadable)`. Nothing shows the value by accident, as the type has neither `Deref` nor `Serialize`.
//!
//! The ciphertext stays until somebody gives another value, because a key found later may still open it. A model that
//! is saved without a change of the field writes back the bytes it read.
//!
//! [`read`]: LenientEncrypted::read

use std::any::Any;
use std::collections::BTreeSet;
use std::fmt;
use std::sync::{LazyLock, Mutex, PoisonError};

use laravel::crypt::{Encryptable, Encrypted};
use laravel::db::{Decode, Row, Value};
use laravel::model::FillValue;
use laravel::validation::{Field, RuleError, ValidationRule};

/// Shown on a page in the place of a value that cannot be opened. Never stored and never sent anywhere.
pub const UNREADABLE_TEXT: &str = "Texto ilegível: fale com o suporte";

/// In what leaves the system for the person themselves (an export, a table), in the place of such a value.
pub const NOT_READABLE: &str = "Este dado está guardado, mas não pôde ser lido.";

/// What a client reads in the place of such a value: the fault is ours, so the words say whom to ask.
pub const UNAVAILABLE_TO_CLIENT: &str = "Texto indisponível no momento. Fale com o escritório.";

const PLACEHOLDER_REFUSED: &str = "Estas palavras são o aviso de um texto ilegível. Digite outro texto.";

/// The values already in the log of this process, so that a page that is opened again and again does not fill it.
static REPORTED: LazyLock<Mutex<BTreeSet<(&'static str, i64)>>> = LazyLock::new(Mutex::default);

/// No key opens the value, or what it holds has no known form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unreadable;

/// The field holds NULL as well: `Option<LenientEncrypted<T>>` could not take a plain `Option<T>` in `create!` and
/// `update!`, since only this crate's own type may stand there. A column that may be NULL is marked `#[default]`.
#[derive(Clone)]
pub struct LenientEncrypted<T>(Stored<T>);

#[derive(Clone)]
enum Stored<T> {
    Null,
    Open(Encrypted<T>),
    /// The text of the column, as it is.
    Unreadable(String),
}

impl<T> Default for LenientEncrypted<T> {
    /// NULL.
    fn default() -> Self {
        Self(Stored::Null)
    }
}

impl<T> LenientEncrypted<T> {
    pub const fn is_none(&self) -> bool {
        matches!(self.0, Stored::Null)
    }

    pub const fn is_some(&self) -> bool {
        !self.is_none()
    }

    /// The value, `None` for NULL. `table` and `id` name the record in the log when the value cannot be opened: once
    /// for each record and process, never with content.
    pub fn read(&self, table: &'static str, id: i64) -> Result<Option<&T>, Unreadable> {
        match &self.0 {
            Stored::Null => Ok(None),
            Stored::Open(value) => Ok(Some(value)),
            Stored::Unreadable(_) => {
                report_unreadable(table, id);
                Err(Unreadable)
            }
        }
    }

    pub const fn is_unreadable(&self) -> bool {
        matches!(self.0, Stored::Unreadable(_))
    }

    /// Whether a previous key encrypted the value.
    pub const fn uses_previous_key(&self) -> bool {
        matches!(&self.0, Stored::Open(value) if value.uses_previous_key())
    }
}

impl LenientEncrypted<String> {
    /// The text for a page that only shows it. Never for a form: the person would save the words of the fault.
    pub fn shown(&self, table: &'static str, id: i64) -> Option<String> {
        match self.read(table, id) {
            Ok(text) => text.cloned(),
            Err(Unreadable) => Some(UNREADABLE_TEXT.to_owned()),
        }
    }

    /// The text for the portal of the client.
    pub fn for_client(&self, table: &'static str, id: i64) -> Option<String> {
        match self.read(table, id) {
            Ok(text) => text.cloned(),
            Err(Unreadable) => Some(UNAVAILABLE_TO_CLIENT.to_owned()),
        }
    }

    /// The text for something that leaves the system: it says that the value could not be read, in other words than
    /// the page.
    pub fn exported(&self, table: &'static str, id: i64) -> Option<String> {
        match self.read(table, id) {
            Ok(text) => text.cloned(),
            Err(Unreadable) => Some(NOT_READABLE.to_owned()),
        }
    }
}

/// [`LenientEncrypted::shown`] for a column that is never NULL.
pub fn shown(text: &LenientEncrypted<String>, table: &'static str, id: i64) -> String {
    text.shown(table, id).unwrap_or_default()
}

impl<T: Encryptable + PartialEq> LenientEncrypted<T> {
    /// What the column holds after somebody saved a form with `typed` in this field. A value that cannot be opened
    /// stays unless something was typed: the form shows it as an empty field, so an empty one is no order to delete.
    /// The same value keeps its ciphertext, so the save does not count as a change.
    pub async fn after_form(&self, typed: Option<T>) -> laravel::Result<Self> {
        match (&self.0, typed) {
            (Stored::Unreadable(_), None) => Ok(self.clone()),
            (Stored::Open(stored), Some(typed)) if **stored == typed && !stored.uses_previous_key() => Ok(self.clone()),
            (_, typed) => encrypted(typed).await,
        }
    }
}

/// [`LenientEncrypted::exported`] for a column that is never NULL.
pub fn exported(text: &LenientEncrypted<String>, table: &'static str, id: i64) -> String {
    text.exported(table, id).unwrap_or_default()
}

/// A text that [`shown`] made for a page, for something that leaves the system: `instead` stands in the place of the
/// words of the page.
pub fn outside(text: String, instead: &str) -> String {
    if is_placeholder(&text) {
        instead.to_owned()
    } else {
        text
    }
}

/// One line in the log for each record and process: table and ID, never content. For a value that another type holds,
/// such as the title of a Vault document.
pub fn report_unreadable(table: &'static str, id: i64) {
    let mut reported = REPORTED.lock().unwrap_or_else(PoisonError::into_inner);
    if reported.insert((table, id)) {
        tracing::error!(table, id, "no key opens a stored value of this record");
    }
}

async fn encrypted<T: Encryptable>(value: Option<T>) -> laravel::Result<LenientEncrypted<T>> {
    let Some(value) = value else {
        return Ok(LenientEncrypted(Stored::Null));
    };
    refuse_placeholder(&value)?;
    let value = <T as FillValue<Encrypted<T>>>::fill(value).await?;
    Ok(LenientEncrypted(Stored::Open(value)))
}

/// The last line of defence: what a page shows for an unreadable value is not a value.
fn refuse_placeholder(value: &dyn Any) -> laravel::Result<()> {
    if value.downcast_ref::<String>().is_some_and(|text| is_placeholder(text)) {
        return Err(placeholder_refused());
    }
    Ok(())
}

pub fn placeholder_refused() -> laravel::Error {
    laravel::abort_with(422, PLACEHOLDER_REFUSED)
}

pub fn is_placeholder(text: &str) -> bool {
    text.trim() == UNREADABLE_TEXT
}

/// A text that comes without a form, so that nobody could be asked for another: a message, the name in a WhatsApp
/// profile, an answer of the AI. In quotation marks, the words are what somebody wrote and no notice of a fault.
pub fn from_outside(text: String) -> String {
    if is_placeholder(&text) {
        return format!("“{}”", text.trim());
    }
    text
}

/// For the forms that fill such a column: a person who types those words gets an answer at the field.
pub struct NotThePlaceholder;

impl ValidationRule for NotThePlaceholder {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        if field.value.and_then(|v| v.as_str()).is_some_and(is_placeholder) {
            return Err(field.reject(PLACEHOLDER_REFUSED));
        }
        Ok(())
    }
}

impl<T> fmt::Debug for LenientEncrypted<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.0 {
            Stored::Null => "LenientEncrypted(null)",
            Stored::Open(_) => "LenientEncrypted([redacted])",
            Stored::Unreadable(_) => "LenientEncrypted([unreadable])",
        })
    }
}

impl<T: Encryptable> Decode for LenientEncrypted<T> {
    const NULLABLE: bool = true;

    fn decode(row: &Row, index: usize) -> laravel::Result<Self> {
        let Some(stored) = Option::<String>::decode(row, index)? else {
            return Ok(Self(Stored::Null));
        };
        Ok(Self(
            Encrypted::decode(row, index).map_or(Stored::Unreadable(stored), Stored::Open),
        ))
    }
}

impl<T> From<LenientEncrypted<T>> for Value<'_> {
    fn from(value: LenientEncrypted<T>) -> Self {
        match value.0 {
            Stored::Null => Option::<String>::None.into(),
            Stored::Open(value) => value.into(),
            Stored::Unreadable(stored) => stored.into(),
        }
    }
}

impl<'a, T> From<&'a LenientEncrypted<T>> for Value<'a> {
    fn from(value: &'a LenientEncrypted<T>) -> Self {
        match &value.0 {
            Stored::Null => Option::<String>::None.into(),
            Stored::Open(value) => value.into(),
            Stored::Unreadable(stored) => stored.as_str().into(),
        }
    }
}

impl FillValue<LenientEncrypted<String>> for String {
    async fn fill(self) -> laravel::Result<LenientEncrypted<String>> {
        encrypted(Some(self)).await
    }
}

impl<T: Encryptable> FillValue<LenientEncrypted<T>> for Option<T> {
    async fn fill(self) -> laravel::Result<LenientEncrypted<T>> {
        encrypted(self).await
    }
}
