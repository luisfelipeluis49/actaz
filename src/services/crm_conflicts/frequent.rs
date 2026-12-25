//! The opposing parties a firm marked as frequent (ADR 0025). A bank or the INSS stands against the firm in case after
//! case, and a warning on each one teaches people to stop reading warnings. A mark silences one cell of the table only:
//! the opposing party of the subject against the opposing party of a registered case.
//!
//! Only an equal name or an equal CNPJ is marked, never a similar name. Names are compared in memory: the text of a
//! sealed case never becomes a SQL parameter.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use laravel::crypt::{self, Encrypter};
use laravel::db::query;
use serde::Serialize;

use crate::support::blind_index::firm_index;

use super::DOCUMENT_LABEL;
use super::matching::{MatchKind, Name, normalize_name};
use super::party_names::{is_list, names_one, names_without, segments};
use super::party_words::names_somebody;

/// The most characters of a name that can be marked.
const MAX_NAME: usize = 255;

/// The marks of one firm, as a check reads them.
#[derive(Default)]
pub(super) struct Marks {
    names: BTreeMap<i64, String>,
    keys: HashMap<String, i64>,
    /// The digest of each marked CNPJ under every key of the application.
    documents: HashMap<String, i64>,
}

/// What the marks say about the text of one opposing party.
pub(super) struct Reading {
    /// The names that stay when the marked ones are cut out.
    pub(super) rest: Vec<String>,
    /// The marked parties that the text names.
    pub(super) marks: BTreeSet<i64>,
}

/// A case that the marks left without a warning.
pub(super) struct Silenced {
    pub(super) case_id: i64,
    pub(super) sealed: bool,
    pub(super) marks: BTreeSet<i64>,
}

/// What a result says about one marked party of the subject, so that a check is never silent about it.
#[derive(Serialize)]
pub struct FrequentNote {
    pub name: String,
    /// The cases that the reader may see and that gave no warning. Zero says nothing about the others.
    pub cases: usize,
}

/// A name of a match that the reader may mark, as the subject writes it.
#[derive(Clone, Debug)]
pub struct Offer {
    pub name: String,
    pub key: String,
    /// The CNPJ of the opposing party of the subject, when the text names only them.
    pub cnpj: Option<String>,
}

impl Marks {
    pub(super) async fn load(encrypter: &Encrypter, firm_id: i64) -> laravel::Result<Self> {
        let rows = query!(
            "SELECT id, name, name_key, document FROM frequent_opposing_parties WHERE firm_id = {firm_id} ORDER BY id"
        )
        .select_as::<(i64, String, String, Option<String>)>()
        .await?;
        let mut marks = Self::default();
        for (id, name, key, document) in rows {
            marks.names.insert(id, name);
            marks.keys.insert(key, id);
            if let Some(stored) = document {
                marks.add_document(encrypter, firm_id, id, &stored);
            }
        }
        Ok(marks)
    }

    /// A number that no key opens leaves the mark with its name only, so it silences less and never more.
    fn add_document(&mut self, encrypter: &Encrypter, firm_id: i64, id: i64, stored: &str) {
        let Ok(digits) = crypt::decrypt_string(stored) else {
            tracing::warn!(firm_id, id, "document of a frequent opposing party cannot be decrypted");
            return;
        };
        for key in encrypter.keys() {
            let index = firm_index(key, DOCUMENT_LABEL, firm_id, &digits);
            self.documents.insert(index, id);
        }
    }

    pub(super) fn of_document(&self, index: Option<&str>) -> Option<i64> {
        self.documents.get(index?).copied()
    }

    pub(super) fn name(&self, id: i64) -> Option<&str> {
        self.names.get(&id).map(String::as_str)
    }

    /// `extra`: the name of the party of the subject that a marked CNPJ identifies, with that mark.
    pub(super) fn read(&self, text: &str, extra: Option<&(String, i64)>) -> Reading {
        let mut marks = BTreeSet::new();
        let rest = names_without(text, |name| {
            let by_document = extra.filter(|(key, _)| key == name).map(|(_, id)| *id);
            let id = self.keys.get(name).copied().or(by_document);
            marks.extend(id);
            id.is_some()
        });
        Reading { rest, marks }
    }

    /// The names that are equal on both sides and not marked yet, the longest first. "Banco Aurora e outros" is offered
    /// as "Banco Aurora".
    pub(super) fn offers(&self, text: &str, theirs: &[Name], cnpj: Option<&str>) -> Vec<Offer> {
        let mut found = BTreeMap::new();
        for range in segments(text) {
            let slice = text[range].trim_matches(|char: char| char.is_whitespace() || ",;:|".contains(char));
            let key = normalize_name(slice);
            let is_common = !key.is_empty() && theirs.iter().any(|name| name.key == key);
            let is_markable = slice.chars().count() <= MAX_NAME && names_somebody(slice) && !is_list(slice);
            if is_common && is_markable && !self.keys.contains_key(&key) {
                found.entry(key).or_insert(slice);
            }
        }
        let cnpj = cnpj.filter(|_| names_one(text));
        let offers = without_longer_forms(found).map(|(key, name)| Offer {
            name: name.to_owned(),
            key,
            cnpj: cnpj.map(str::to_owned),
        });
        let mut offers: Vec<_> = offers.collect();
        offers.sort_by_key(|offer| std::cmp::Reverse(offer.key.len()));
        offers
    }
}

/// Drops a name that is another one with words that name nobody.
fn without_longer_forms(found: BTreeMap<String, &str>) -> impl Iterator<Item = (String, &str)> {
    let keys: Vec<_> = found.keys().cloned().collect();
    found.into_iter().filter(move |(key, slice)| {
        let is_longer_form_of = |other: &String| other != key && names_without(slice, |name| name == other).is_empty();
        !keys.iter().any(is_longer_form_of)
    })
}

/// How a pair that matched still matches when the marked parties are left out on one side or both: `None` when nothing
/// but them is common.
pub(super) fn kind_without(
    mine: &[Name],
    mine_rest: &[Name],
    theirs: &[Name],
    theirs_rest: &[Name],
) -> Option<MatchKind> {
    let pairs = || {
        let from_mine = mine_rest
            .iter()
            .flat_map(|a| theirs.iter().chain(theirs_rest).map(move |b| (a, b)));
        let from_theirs = mine.iter().flat_map(|a| theirs_rest.iter().map(move |b| (a, b)));
        from_mine.chain(from_theirs)
    };
    if pairs().any(|(a, b)| !a.key.is_empty() && a.key == b.key) {
        Some(MatchKind::ExactName)
    } else {
        pairs().any(|(a, b)| a.is_similar(b)).then_some(MatchKind::SimilarName)
    }
}
