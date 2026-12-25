//! The names of comarcas and other places with a calendar of their own, as courts and people write them (#519).

use crate::support::plain_text::fold;

const PLACE_PREFIXES: [&str; 3] = ["comarca de ", "municipio de ", "subsecao judiciaria de "];
/// The Justiça Federal numbers its places: "2ª Subseção Judiciária — Santos".
const FEDERAL_PLACE: &str = "subsecao judiciaria";
/// The TRT2 names its capital "Município de São Paulo (sede)".
const SEAT_SUFFIX: &str = " (sede)";

pub fn is_place(name: &str) -> bool {
    let name = fold(name);
    PLACE_PREFIXES.iter().any(|prefix| name.starts_with(prefix))
}

/// "Comarca de São Paulo", "São Paulo/SP" and "sao paulo" are the same place. Any other word makes it another name.
pub fn place_name(text: &str, state: &str) -> String {
    let name = fold(text);
    let name = name.strip_suffix(SEAT_SUFFIX).unwrap_or(&name);
    let name = PLACE_PREFIXES
        .iter()
        .find_map(|prefix| name.strip_prefix(prefix))
        .unwrap_or(name);
    without_state(name, state).trim().to_string()
}

fn without_state<'a>(name: &'a str, state: &str) -> &'a str {
    if state.is_empty() {
        return name;
    }
    [format!("/{state}"), format!("- {state}"), format!("({state})")]
        .iter()
        .find_map(|suffix| name.strip_suffix(suffix.as_str()))
        .unwrap_or(name)
}

/// The city of a unit, or `None` for one that is not a place, such as a section of the court.
pub fn city_of(unit: &str, state: &str) -> Option<String> {
    if is_place(unit) {
        return Some(place_name(unit, state)).filter(|city| !city.is_empty());
    }
    let (kind, city) = unit.rsplit_once(['—', '–'])?;
    let city = place_name(city, state);
    (fold(kind).contains(FEDERAL_PLACE) && !city.is_empty()).then_some(city)
}

/// Which of these cities a text names, as whole words. A name inside a longer one is not meant: "Santos Dumont" does not
/// name Santos.
pub fn cities_in<'a>(text: &str, cities: &'a [String]) -> Vec<&'a str> {
    let text = fold(text);
    let text: Vec<&str> = words(&text).collect();
    let mut found = Vec::new();
    for city in cities {
        let name: Vec<&str> = words(city).collect();
        let starts = text.windows(name.len().max(1)).enumerate();
        found.extend(
            starts
                .filter(|(_, part)| *part == name)
                .map(|(start, _)| (start, start + name.len(), city.as_str())),
        );
    }
    let inside = |(start, end, _): &(usize, usize, &str)| {
        found
            .iter()
            .any(|(from, to, _)| from <= start && end <= to && to - from > end - start)
    };
    found.iter().filter(|part| !inside(part)).map(|part| part.2).collect()
}

pub fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_names_a_city_only_with_its_whole_name() {
        let cities = ["santos", "santos dumont", "sao jose", "sao jose do rio preto"].map(String::from);
        for (text, named) in [
            ("2ª Vara Cível de SANTOS", vec!["santos"]),
            ("Vara Única de Santos Dumont", vec!["santos dumont"]),
            ("Foro de São José do Rio Preto", vec!["sao jose do rio preto"]),
            ("Santos Dumont, carta de Santos", vec!["santos", "santos dumont"]),
            ("1ª Vara Cível", vec![]),
            ("", vec![]),
        ] {
            assert_eq!(cities_in(text, &cities), named, "{text}");
        }
    }

    #[test]
    fn the_city_of_a_unit() {
        for (unit, city) in [
            ("Comarca de Santos", Some("santos")),
            ("Município de São Paulo (sede)", Some("sao paulo")),
            ("2ª Subseção Judiciária — Santos", Some("santos")),
            ("Seção Judiciária do Estado de São Paulo", None),
        ] {
            assert_eq!(city_of(unit, "sp").as_deref(), city, "{unit}");
        }
    }
}
