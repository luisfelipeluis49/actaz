use serde::Serialize;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

pub fn normalize_name(name: &str) -> String {
    let words: String = name
        .nfkd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    let mut words: Vec<_> = words.split_whitespace().collect();
    loop {
        match words.as_slice() {
            [.., "l", "t", "d", "a"] => words.truncate(words.len() - 4),
            [.., "s", "a"] | [.., "sociedade", "anonima"] => words.truncate(words.len() - 2),
            [.., "ltda" | "limitada" | "sa" | "me" | "epp" | "eireli"] => {
                words.pop();
            }
            _ => return words.join(" "),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchKind {
    Document,
    ExactName,
    SimilarName,
}

pub(super) fn exact_match(
    name: &str,
    document: Option<&str>,
    other_name: &str,
    other_document: Option<&str>,
) -> Option<MatchKind> {
    if document.is_some() && document == other_document {
        Some(MatchKind::Document)
    } else if !name.is_empty() && name == other_name {
        Some(MatchKind::ExactName)
    } else {
        None
    }
}

/// A normalized name with its trigrams, when similar names are compared and it is long enough for that.
pub(super) struct Name {
    pub(super) key: String,
    trigrams: Option<Vec<u64>>,
}

impl Name {
    pub(super) fn new(key: String, with_similar: bool) -> Self {
        let is_long_enough = key.contains(' ') && key.chars().count() >= 8;
        let trigrams = (with_similar && is_long_enough).then(|| trigrams(&key));
        Self { key, trigrams }
    }

    /// The threshold of pg_trgm, 0.6. Sealed text stays in application memory, its trigrams included.
    pub(super) fn is_similar(&self, other: &Self) -> bool {
        let (Some(left), Some(right)) = (&self.trigrams, &other.trigrams) else {
            return false;
        };
        // Most pairs end here: the shorter list cannot hold enough of the longer one.
        if left.len().min(right.len()) * 5 < left.len().max(right.len()) * 3 {
            return false;
        }
        let shared = shared_count(left, right);
        shared * 5 >= (left.len() + right.len() - shared) * 3
    }
}

/// How many trigrams two sorted lists have in common.
fn shared_count(left: &[u64], right: &[u64]) -> usize {
    let (mut i, mut j, mut shared) = (0, 0, 0);
    while i < left.len() && j < right.len() {
        let order = left[i].cmp(&right[j]);
        shared += usize::from(order.is_eq());
        i += usize::from(order.is_le());
        j += usize::from(order.is_ge());
    }
    shared
}

// pg_trgm pads each word with two leading spaces and one trailing space, then compares trigram sets.
fn trigrams(name: &str) -> Vec<u64> {
    let mut trigrams = Vec::with_capacity(name.len() + 1);
    for word in name.split_whitespace() {
        let mut last = [' ', ' '];
        for char in word.chars().chain([' ']) {
            trigrams.push(packed([last[0], last[1], char]));
            last = [last[1], char];
        }
    }
    trigrams.sort_unstable();
    trigrams.dedup();
    trigrams
}

/// Three characters as one number, because a check sorts and compares hundreds of thousands. A character has 21 bits.
fn packed(trigram: [char; 3]) -> u64 {
    trigram
        .into_iter()
        .fold(0, |number, char| (number << 21) | u64::from(char))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_names_without_turning_suffixes_into_names() {
        assert_eq!(normalize_name("  Árvore,   Comércio S/A.  "), "arvore comercio");
        assert_eq!(normalize_name("Ação e Serviços EIRELI — ME"), "acao e servicos");
        assert_eq!(normalize_name("Maria Meireles"), "maria meireles");
        assert_eq!(normalize_name("Ltda.   EPP"), "");
        assert_eq!(normalize_name("João d’Ávila"), "joao d avila");
        assert_eq!(normalize_name("Companhia A\u{301}rvore L.T.D.A."), "companhia arvore");
    }

    #[test]
    fn identifiers_match_even_when_names_differ() {
        assert_eq!(
            exact_match("antigo", Some("digest"), "novo", Some("digest")),
            Some(MatchKind::Document)
        );
        assert_eq!(exact_match("arvore", None, "arvore", None), Some(MatchKind::ExactName));
        assert_eq!(exact_match("", None, "", None), None);
    }

    #[test]
    fn sealed_name_similarity_obeys_the_postgres_threshold() {
        let name = |key: &str| Name::new(key.to_owned(), true);
        let mirante = name("escritorio mirante");
        assert!(mirante.is_similar(&name("escritorio miranti")));
        assert!(!mirante.is_similar(&name("escritorio aurora")));
        assert!(!Name::new("escritorio mirante".into(), false).is_similar(&mirante));
        for short in ["malva", "", "ana", "ana a", "alexandre"] {
            assert!(!name(short).is_similar(&name(short)), "{short}");
        }
        assert!(name("ana dias").is_similar(&name("ana dias")));
    }
}
