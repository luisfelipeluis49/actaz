//! Hides CPF and CNPJ in the error texts of an authority before they are stored readable (#459, ADR 0086).

use crate::support::br_documents::valid_cnpj;

const CPF_LEN: usize = 11;
const CNPJ_LEN: usize = 14;
/// A longer word is an access key or a document id, which a person needs to read.
const MAX_WORD_LEN: usize = 24;

/// The first `max_chars` of the text without its CPF and CNPJ, with or without dots, dashes and slashes. A number does
/// not need valid check digits: the authority may be repeating a wrong one.
pub(super) fn hide_tax_ids(text: &str, max_chars: usize) -> String {
    // The replacements are at most a third shorter, so what is cut here never reaches the result.
    let chars: Vec<char> = text.chars().take(max_chars * 2).collect();
    let mut hidden = String::with_capacity(chars.len());
    let mut at = 0;
    while at < chars.len() {
        if let Some((end, name)) = tax_id_at(&chars, at) {
            hidden.push_str(name);
            at = end;
        } else {
            hidden.push(chars[at]);
            at += 1;
        }
    }
    hidden.chars().take(max_chars).collect()
}

/// End and replacement of the number that starts exactly here.
fn tax_id_at(chars: &[char], start: usize) -> Option<(usize, &'static str)> {
    let previous = start.checked_sub(1).map(|index| chars[index]);
    if word_len(chars, start) > MAX_WORD_LEN || !chars[start].is_ascii_alphanumeric() {
        return None;
    }
    if chars[start].is_ascii_digit() && !previous.is_some_and(|c| c.is_ascii_digit()) {
        if let Some((end, _)) = take(chars, start, CNPJ_LEN, |c| c.is_ascii_digit()) {
            return Some((end, "[CNPJ oculto]"));
        }
        if let Some((end, _)) = take(chars, start, CPF_LEN, |c| c.is_ascii_digit()) {
            return Some((end, "[CPF oculto]"));
        }
    }
    if previous.is_some_and(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    // A CNPJ with letters is told apart from a word by its check digits.
    let (end, found) = take(chars, start, CNPJ_LEN, |c| c.is_ascii_alphanumeric())?;
    valid_cnpj(&found.to_ascii_uppercase()).then_some((end, "[CNPJ oculto]"))
}

/// Length of the letters and digits around `at`.
fn word_len(chars: &[char], at: usize) -> usize {
    let is_part = |c: &&char| c.is_ascii_alphanumeric();
    chars[..at].iter().rev().take_while(is_part).count() + chars[at..].iter().take_while(is_part).count()
}

/// Exactly `len` accepted characters, with at most one separator between two of them.
fn take(chars: &[char], start: usize, len: usize, accepts: fn(char) -> bool) -> Option<(usize, String)> {
    let mut found = String::with_capacity(len);
    let mut at = start;
    while found.len() < len {
        let separated = !found.is_empty() && matches!(chars.get(at), Some('.' | '-' | '/'));
        at += usize::from(separated);
        found.push(*chars.get(at).filter(|c| accepts(**c))?);
        at += 1;
    }
    let goes_on = chars.get(at).is_some_and(|c| accepts(*c));
    (!goes_on).then_some((at, found))
}

#[cfg(test)]
mod tests {
    use super::hide_tax_ids;

    #[test]
    fn every_way_to_write_a_tax_id_is_hidden() {
        for (text, expected) in [
            ("O CPF 123.456.789-09 é inválido.", "O CPF [CPF oculto] é inválido."),
            ("CPF:12345678909", "CPF:[CPF oculto]"),
            ("CPF12345678909, corrija", "CPF[CPF oculto], corrija"),
            ("<CNPJ>11222333000181</CNPJ>", "<CNPJ>[CNPJ oculto]</CNPJ>"),
            ("11.222.333/0001-81.", "[CNPJ oculto]."),
            ("11222333/0001-81", "[CNPJ oculto]"),
            ("11222333000181/12345678909", "[CNPJ oculto]/[CPF oculto]"),
            ("Nº 1-11222333000181", "Nº 1-[CNPJ oculto]"),
            ("CNPJ 12.ABC.345/01DE-35", "CNPJ [CNPJ oculto]"),
            ("CNPJ 12ABC34501DE35", "CNPJ [CNPJ oculto]"),
        ] {
            assert_eq!(hide_tax_ids(text, 200), expected, "{text}");
        }
    }

    #[test]
    fn other_numbers_stay_readable() {
        for text in [
            "CCM 12345678, RPS 00001 número 42",
            "Alíquota entre 2% e 5% em 05/03/2027, valor R$ 1.000,00",
            "Chave 35503081211222333000181000000000032127030000000017",
            "Chave 355030822112223330001810000000001001261200000A7K00",
            "Id DPS355030821122233300018100001000000000000001",
            "Referência REFERENCIA2027 é outra coisa",
            "",
        ] {
            assert_eq!(hide_tax_ids(text, 200), text);
        }
    }

    #[test]
    fn a_long_text_is_cut_after_the_numbers_are_hidden() {
        let text = "123.456.789-09 ".repeat(100);
        let hidden = hide_tax_ids(&text, 50);
        assert_eq!(hidden.chars().count(), 50);
        assert!(!hidden.contains(|c: char| c.is_ascii_digit()), "{hidden}");
    }
}
