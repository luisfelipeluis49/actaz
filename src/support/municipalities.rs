//! The 5,571 municipalities of Brazil with their IBGE code, for addresses (#519, ADR 0096).
//!
//! `municipalities.csv` comes from the localities service of the IBGE
//! (<https://servicodados.ibge.gov.br/api/v1/localidades/municipios>, read on 2026-12-25). The app never asks the
//! service, so no address leaves the machine.

use std::sync::LazyLock;

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// One municipality: code of 7 digits, state and name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Municipality {
    pub code: &'static str,
    pub state: &'static str,
    pub name: &'static str,
}

static ALL: LazyLock<Vec<(Municipality, String)>> = LazyLock::new(|| {
    include_str!("municipalities.csv")
        .lines()
        .filter_map(|line| {
            let mut parts = line.splitn(3, ';');
            let (code, state, name) = (parts.next()?, parts.next()?, parts.next()?);
            Some((Municipality { code, state, name }, fold(name)))
        })
        .collect()
});

fn fold(text: &str) -> String {
    text.nfd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .collect()
}

impl Municipality {
    pub fn find(code: &str) -> Option<Self> {
        ALL.iter().map(|(city, _)| *city).find(|city| city.code == code)
    }

    /// `São Paulo/SP`.
    pub fn label(&self) -> String {
        format!("{}/{}", self.name, self.state)
    }

    /// The municipalities whose name has the text, without regard to accents: first the same name, then those that begin
    /// with it. The state may follow the name (`bom jesus/pi`).
    pub fn search(typed: &str, limit: usize) -> Vec<Self> {
        let (name, state) = match typed.rsplit_once(['/', ',']) {
            Some((name, state)) => (name, state.trim().to_uppercase()),
            None => (typed, String::new()),
        };
        let name = fold(name.trim());
        let mut found: Vec<(u8, &str, Self)> = ALL
            .iter()
            .filter(|(city, folded)| folded.contains(&name) && city.state.starts_with(&state))
            .map(|(city, folded)| {
                let rank = match folded {
                    _ if *folded == name => 0,
                    _ if folded.starts_with(&name) => 1,
                    _ => 2,
                };
                (rank, folded.as_str(), *city)
            })
            .collect();
        found.sort_by_key(|(rank, folded, city)| (*rank, *folded, city.state));
        found.into_iter().take(limit).map(|(_, _, city)| city).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_city_by_code_and_by_name_without_accents() {
        assert_eq!(ALL.len(), 5571);
        assert_eq!(Municipality::find("3550308").unwrap().label(), "São Paulo/SP");
        assert_eq!(Municipality::find("0000000"), None);
        assert_eq!(Municipality::search("sao paulo", 5)[0].code, "3550308");
        assert_eq!(Municipality::search("bom jesus/pi", 5)[0].label(), "Bom Jesus/PI");
        assert!(Municipality::search("xyzw", 5).is_empty());
    }
}
