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

/// Words that name nobody: "João Lima e outros", "réus desconhecidos".
const NOBODY: &[&str] = &[
    "e",
    "outro",
    "outra",
    "outros",
    "outras",
    "demais",
    "reu",
    "re",
    "reus",
    "res",
    "parte",
    "partes",
    "terceiro",
    "terceiros",
    "desconhecido",
    "desconhecida",
    "desconhecidos",
    "incertos",
    "et",
    "al",
];

/// Words that many company names share. Alone, after "Aurora Comércio e Serviços" was split, they say nothing.
const COMMON: &[&str] = &[
    "comercio",
    "comercial",
    "industria",
    "industrial",
    "servico",
    "servicos",
    "filho",
    "filhos",
    "irmao",
    "irmaos",
    "cia",
    "companhia",
    "associados",
    "advogados",
    "participacoes",
    "empreendimentos",
    "representacoes",
    "transportes",
    "importacao",
    "exportacao",
    "distribuicao",
    "logistica",
    "consultoria",
    "construcoes",
    "incorporacoes",
    "administracao",
    "tecnologia",
    "espolio",
];

/// Whether the text of an opposing party can be compared at all: "-", "Ltda." and "Outros" cannot.
pub(super) fn names_somebody(text: &str) -> bool {
    normalize_name(text)
        .split(' ')
        .any(|word| !word.is_empty() && !NOBODY.contains(&word))
}

/// The separators of a list of people, the stronger first. Each piece is a name of its own before it is split again:
/// "Comércio e Serviços Aurora Ltda; Reis & Lima".
const SEPARATORS: [fn(&str) -> Vec<String>; 4] = [
    |text| text.split([';', '\n']).map(str::to_owned).collect(),
    |text| text.split([',', '(', ')']).map(str::to_owned).collect(),
    |text| split_at_words(text, &["/", "&"]),
    |text| split_at_words(text, &["e", "E"]),
];

/// Splits where one of the words stands alone, so "S/A" and "Comercial" stay whole.
fn split_at_words(text: &str, separators: &[&str]) -> Vec<String> {
    let words: Vec<_> = text.split_whitespace().collect();
    words
        .split(|word| separators.contains(word))
        .map(|piece| piece.join(" "))
        .collect()
}

/// The names in an opposing party, which is free text: the whole text first (`key` when it is stored), then each person in
/// "Banco Aurora S.A.; João Lima e outros". A name of one word is compared too, but only with an equal one.
pub(super) fn party_names(text: &str, key: Option<String>) -> Vec<String> {
    let mut names = vec![key.unwrap_or_else(|| normalize_name(text))];
    add_names(text, &SEPARATORS, &mut names);
    names
}

fn add_names(text: &str, separators: &[fn(&str) -> Vec<String>], names: &mut Vec<String>) {
    let name = normalize_name(text);
    if says_who(&name) && !names.contains(&name) {
        names.push(name);
    }
    if let Some((split, weaker)) = separators.split_first() {
        for piece in split(text) {
            add_names(&piece, weaker, names);
        }
    }
}

fn says_who(name: &str) -> bool {
    let is_word = |word: &str| word.chars().count() > 1 && word.contains(char::is_alphabetic);
    name.split(' ')
        .any(|word| is_word(word) && !NOBODY.contains(&word) && !COMMON.contains(&word))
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

    fn parts(text: &str) -> Vec<String> {
        party_names(text, None).split_off(1)
    }

    #[test]
    fn finds_each_person_in_the_text_of_a_case() {
        assert_eq!(party_names("Maria Meireles", None), ["maria meireles"]);
        assert_eq!(party_names("Maria", Some("chave".into())), ["chave", "maria"]);
        assert_eq!(parts("João Lima e outros"), ["joao lima"]);
        assert_eq!(parts("Bradesco S.A. e outros"), ["bradesco"]);
        assert_eq!(parts("Bradesco S.A.; João Lima"), ["bradesco", "joao lima"]);
        assert_eq!(parts("Oi S/A / Ana Reis"), ["oi", "ana reis"]);
        assert_eq!(parts("Ana Reis & Bia Reis"), ["ana reis", "bia reis"]);
        assert_eq!(
            parts("Banco Aurora S.A.; JOÃO LIMA E ANA REIS"),
            ["banco aurora", "joao lima e ana reis", "joao lima", "ana reis"]
        );
        assert_eq!(
            parts("Comércio e Serviços Aurora Ltda; João Lima"),
            ["comercio e servicos aurora", "servicos aurora", "joao lima"]
        );
        assert_eq!(parts("Silva, Souza & Cia; Ana Reis")[..2], ["silva souza cia", "silva"]);
        assert_eq!(parts("João Lima e outros (3)"), ["joao lima e outros", "joao lima"]);
    }

    #[test]
    fn no_name_of_a_long_list_is_dropped() {
        let people: Vec<_> = (0..40).map(|n| format!("Pessoa{n}")).collect();
        let names = party_names(&people.join("; "), None);
        assert_eq!(names.len(), 41);
        assert_eq!(names[40], "pessoa39");
    }

    #[test]
    fn a_word_that_many_companies_share_is_no_name() {
        assert_eq!(parts("Silva e Filhos Ltda."), ["silva"]);
        assert_eq!(parts("Aurora Comércio e Serviços ME"), ["aurora comercio"]);
        for nobody in ["-", "Ltda.", "S/A", "", "Outros", "e outros", "Réus desconhecidos"] {
            assert!(!names_somebody(nobody), "{nobody}");
            assert!(parts(nobody).is_empty(), "{nobody}");
        }
        assert!(names_somebody("Oi S.A.") && names_somebody("Comercial Ltda."));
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
