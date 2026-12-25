use std::collections::HashSet;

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

/// How many people of one text are compared by their own name.
const MAX_NAMES_IN_TEXT: usize = 12;

/// The names in the opposing party of a case, which is free text: the whole text first, then each person in
/// "Banco Aurora S.A.; João Lima e outros". A part needs two words, because one word says too little about who it is.
pub(super) fn party_names(text: &str) -> Vec<String> {
    let mut names = vec![normalize_name(text)];
    for part in text.split([';', ',', '(', ')', '\n']) {
        let words: Vec<_> = part.split_whitespace().collect();
        for person in words.split(|word| word.eq_ignore_ascii_case("e")) {
            let name = normalize_name(&person.join(" "));
            let others = name.starts_with("outro") || name.starts_with("outra");
            if name.contains(' ') && !others && !names.contains(&name) && names.len() <= MAX_NAMES_IN_TEXT {
                names.push(name);
            }
        }
    }
    names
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

// pg_trgm pads each word with two leading spaces and one trailing space, then compares trigram sets.
// Sealed text stays in application memory, including its normalized form and trigrams.
pub(super) struct FuzzyName(HashSet<[char; 3]>);

impl FuzzyName {
    pub(super) fn new(name: &str) -> Option<Self> {
        (name.contains(' ') && name.chars().count() >= 8).then(|| Self(trigrams(name)))
    }

    pub(super) fn is_similar(&self, other: &Self) -> bool {
        let shared = self.0.intersection(&other.0).count();
        let total = self.0.len() + other.0.len() - shared;
        shared * 5 >= total * 3
    }
}

fn trigrams(name: &str) -> HashSet<[char; 3]> {
    name.split_whitespace()
        .flat_map(|word| {
            let chars: Vec<_> = [' ', ' '].into_iter().chain(word.chars()).chain([' ']).collect();
            chars
                .windows(3)
                .map(|window| [window[0], window[1], window[2]])
                .collect::<Vec<_>>()
        })
        .collect()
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
    fn finds_each_person_in_the_text_of_a_case() {
        assert_eq!(party_names("Maria Meireles"), ["maria meireles"]);
        assert_eq!(party_names("João Lima e outros"), ["joao lima e outros", "joao lima"]);
        assert_eq!(
            party_names("Banco Aurora S.A.; JOÃO LIMA E ANA REIS"),
            [
                "banco aurora s a joao lima e ana reis",
                "banco aurora",
                "joao lima",
                "ana reis"
            ]
        );
        assert_eq!(party_names("Reis e Lima Ltda."), ["reis e lima"]);
        assert_eq!(party_names("Ltda."), [""]);
        assert!(party_names(&"Ana Reis Um, Bia Reis Dois; ".repeat(40)).len() <= MAX_NAMES_IN_TEXT + 1);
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
        let mirante = FuzzyName::new("escritorio mirante").unwrap();
        assert!(mirante.is_similar(&FuzzyName::new("escritorio miranti").unwrap()));
        assert!(FuzzyName::new("malva").is_none());
        assert!(FuzzyName::new("").is_none());
        assert!(FuzzyName::new("ana").is_none());
        assert!(FuzzyName::new("ana a").is_none());
        assert!(FuzzyName::new("alexandre").is_none());
        assert!(FuzzyName::new("ana dias").is_some());
    }
}
