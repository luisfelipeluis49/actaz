//! The people in an opposing party, which is free text: "Banco Aurora S.A.; João Lima e outros" (ADR 0025).
//!
//! A name that is not found here is a silent miss, so a doubtful separator splits, and the text around it is kept too.

use std::ops::Range;

use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use super::matching::normalize_name;
use super::party_words::{is_company_end, is_list_number, is_somebody, stands_alone};

/// What stands between two people, the strongest first.
#[derive(Clone, Copy, PartialEq)]
enum Separator {
    /// `;`, `|` or a line break.
    List,
    /// "1)", "2.", "a)".
    Item,
    /// `,`, `/`, a bracket, "e/ou", "vs", "representado por", "sua esposa".
    Person,
    /// Also part of many company names: "Souza & Cia".
    Ampersand,
    /// "e", "ou", " - ", "+", " x ": "Comércio e Serviços Aurora".
    Joint,
}

struct Cut {
    range: Range<usize>,
    separator: Separator,
}

/// The names to compare: the whole text first (`key` when it is stored), then each person in it. Empty when the text names
/// nobody.
pub(super) fn party_names(text: &str, key: Option<String>) -> Vec<String> {
    let whole = key.unwrap_or_else(|| normalize_name(text));
    if !is_somebody(text, &whole) {
        return Vec::new();
    }
    let mut names = Names {
        text,
        found: vec![whole],
    };
    let cuts = Scanner::new(text).cuts();
    if !cuts.is_empty() {
        names.split(
            0..text.len(),
            &cuts,
            &[Separator::List, Separator::Item, Separator::Person],
        );
    }
    names.found
}

struct Names<'t> {
    text: &'t str,
    found: Vec<String>,
}

/// Words before a name that belong to the matter and not to the person.
const TITLES: [&str; 12] = [
    "espolio de ",
    "espolio do ",
    "espolio da ",
    "herdeiros de ",
    "sucessores de ",
    "massa falida de ",
    "massa falida da ",
    "massa falida do ",
    "sr ",
    "sra ",
    "dr ",
    "dra ",
];

impl Names<'_> {
    /// Every piece is a name of its own before it is split again: "Comércio e Serviços Aurora Ltda; Reis & Lima".
    fn split(&mut self, range: Range<usize>, cuts: &[Cut], separators: &[Separator]) {
        let Some((separator, weaker)) = separators.split_first() else {
            return self.split_joined(range, cuts);
        };
        for (piece, inner) in pieces(range, cuts, |cut| cut.separator == *separator) {
            // Only a whole entry of the list may be one letter: "X; João Lima".
            self.add(piece.clone(), |name| name.len() > 1 || *separator == Separator::List);
            self.split(piece, inner, weaker);
        }
    }

    /// The rest may stand between two people or inside one name, so neighbours are compared together too.
    fn split_joined(&mut self, range: Range<usize>, cuts: &[Cut]) {
        if cuts.is_empty() {
            return;
        }
        let singles: Vec<_> = pieces(range, cuts, |_| true)
            .into_iter()
            .map(|(piece, _)| piece)
            .collect();
        for (index, piece) in singles.iter().enumerate() {
            let beside = |separator| {
                let mut around = cuts[index.saturating_sub(1)..cuts.len().min(index + 1)].iter();
                around.any(|cut| cut.separator == separator)
            };
            let (joint, ampersand) = (beside(Separator::Joint), beside(Separator::Ampersand));
            self.add(piece.clone(), |name| {
                name.len() > 1 && (!joint || stands_alone(name)) && (!ampersand || !is_company_end(name))
            });
            for last in singles.iter().skip(index + 1).take(2) {
                self.add(piece.start..last.end, |_| true);
            }
        }
    }

    fn add(&mut self, range: Range<usize>, is_kept: impl Fn(&str) -> bool) {
        let text = &self.text[range];
        let name = normalize_name(text);
        if !is_somebody(text, &name) || !is_kept(&name) {
            return;
        }
        let person = TITLES.iter().find_map(|title| name.strip_prefix(title));
        for name in [person.map(str::to_owned), Some(name)].into_iter().flatten().rev() {
            if !self.found.contains(&name) {
                self.found.push(name);
            }
        }
    }
}

/// Splits the range at the cuts of one kind, each piece with the other cuts inside it.
fn pieces(range: Range<usize>, cuts: &[Cut], is_cut: impl Fn(&Cut) -> bool) -> Vec<(Range<usize>, &[Cut])> {
    let (mut start, mut first) = (range.start, 0);
    let mut pieces = Vec::new();
    for (index, cut) in cuts.iter().enumerate().filter(|(_, cut)| is_cut(cut)) {
        pieces.push((start..cut.range.start, &cuts[first..index]));
        (start, first) = (cut.range.end, index + 1);
    }
    pieces.push((start..range.end, &cuts[first..]));
    pieces
}

struct Token {
    range: Range<usize>,
    /// Without accents and capitals, and without the dot of "vs.".
    word: String,
}

/// Characters that never stand inside a name, each a token of its own.
fn punctuation(char: char) -> Option<Separator> {
    match char {
        ';' | '\n' | '\r' | '|' | '•' => Some(Separator::List),
        ',' | ':' | '(' | ')' | '[' | ']' => Some(Separator::Person),
        _ => None,
    }
}

fn tokens(text: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut start = 0;
    let mut close = |range: Range<usize>| {
        if !range.is_empty() {
            let word = folded(&text[range.clone()]);
            tokens.push(Token { range, word });
        }
    };
    for (at, char) in text.char_indices() {
        let end = at + char.len_utf8();
        if punctuation(char).is_some() {
            close(start..at);
            close(at..end);
            start = end;
        } else if char.is_whitespace() {
            close(start..at);
            start = end;
        }
    }
    close(start..text.len());
    tokens
}

fn folded(text: &str) -> String {
    let word: String = if text.is_ascii() {
        text.to_ascii_lowercase()
    } else {
        let letters = text.nfkd().filter(|char| !is_combining_mark(*char));
        letters.flat_map(char::to_lowercase).collect()
    };
    match word.strip_suffix('.') {
        Some(short) if short.chars().count() > 1 => short.to_owned(),
        _ => word,
    }
}

fn size(text: &str) -> usize {
    text.chars().filter(|char| char.is_alphanumeric()).count()
}

fn is_symbol(char: char) -> bool {
    matches!(char, '/' | '&' | '+' | '-' | '–' | '—')
}

fn separator_of(symbol: char) -> Separator {
    match symbol {
        '/' => Separator::Person,
        '&' => Separator::Ampersand,
        _ => Separator::Joint,
    }
}

const SPEAKS_FOR: [&str; 6] = ["representad", "assistid", "presentad", "substituid", "rep", "repr"];
const BY: [&str; 5] = ["por", "pelo", "pela", "pelos", "pelas"];
const OWN: [&str; 4] = ["seu", "sua", "seus", "suas"];
/// Followed by the name of another person: "e esposa Ana Reis".
const SPOUSES: &str = "esposa esposo marido mulher conjuge companheira companheiro inventariante";
/// The same after "seu", "sua" or "por": alone they may be part of a name, as in "João Lima Filho".
const RELATIVES: &str = "mae pai pais genitor genitora genitores tutor tutora curador curadora socio socia socios \
    administrador administradora representante representantes legal legais procurador procuradora sindico sindica filho \
    filha filhos filhas irmao irma avo tio tia gerente diretor diretora presidente bastante";

fn is_in(list: &str, word: &str) -> bool {
    list.split_whitespace().any(|entry| entry == word)
}

struct Scanner<'t> {
    text: &'t str,
    tokens: Vec<Token>,
    cuts: Vec<Cut>,
}

impl<'t> Scanner<'t> {
    fn new(text: &'t str) -> Self {
        let (tokens, cuts) = (tokens(text), Vec::new());
        Self { text, tokens, cuts }
    }

    /// Everything that separates two people, in the order of the text.
    fn cuts(mut self) -> Vec<Cut> {
        let mut at = 0;
        while at < self.tokens.len() {
            at = self.read(at);
        }
        self.cuts
    }

    /// Reads one separator or one word, and says where the next one begins.
    fn read(&mut self, at: usize) -> usize {
        let start = self.tokens[at].range.start;
        if let Some((next, end)) = self.item(at) {
            self.cut(start..end, Separator::Item);
            return next;
        }
        if let Some((next, separator)) = self.separator(at) {
            self.cut(start..self.tokens[next - 1].range.end, separator);
            return next;
        }
        self.symbols_inside(at);
        at + 1
    }

    fn cut(&mut self, range: Range<usize>, separator: Separator) {
        self.cuts.push(Cut { range, separator });
    }

    fn word(&self, at: usize) -> &str {
        self.tokens.get(at).map_or("", |token| &token.word)
    }

    /// "1)", "a)", "II)", "1.", "1.João", "1 -": the next token and the end of the mark. Not "(1)", which its brackets
    /// separate.
    fn item(&self, at: usize) -> Option<(usize, usize)> {
        let (token, word) = (&self.tokens[at], self.word(at));
        let end = token.range.end;
        let is_letter = word.len() == 1 && word.as_bytes()[0].is_ascii_lowercase();
        let is_roman = word.len() <= 4 && word.bytes().all(|byte| matches!(byte, b'i' | b'v' | b'x'));
        let is_glued = self.tokens.get(at + 1).is_some_and(|next| next.range.start == end);
        let is_bracketed = at > 0 && self.word(at - 1) == "(";
        if self.word(at + 1) == ")" && is_glued && !is_bracketed && (is_letter || is_roman || is_list_number(word)) {
            return Some((at + 2, end + 1));
        }
        if is_list_number(word) && matches!(self.word(at + 1), "-" | "–" | "—") {
            return Some((at + 2, self.tokens[at + 1].range.end));
        }
        let raw = &self.text[token.range.clone()];
        let digits = raw.bytes().take_while(u8::is_ascii_digit).count();
        let (number, rest) = raw.split_at(digits);
        let name = rest.trim_start_matches(['.', '-', '–']);
        let is_mark = name.is_empty() || (size(name) > 1 && name.starts_with(char::is_alphabetic));
        (is_list_number(number) && name.len() < rest.len() && is_mark).then(|| (at + 1, end - name.len()))
    }

    /// A separator of one or more tokens: the token after it, and its strength.
    fn separator(&self, at: usize) -> Option<(usize, Separator)> {
        let word = self.word(at);
        if let Some(separator) = word.chars().next().and_then(punctuation) {
            return Some((at + 1, separator));
        }
        match word {
            "e" | "ou" | "x" => return Some((at + 1, Separator::Joint)),
            "e/ou" | "vs" | "versus" | "c/" | "s/m" => return Some((at + 1, Separator::Person)),
            _ => {}
        }
        if word.chars().all(is_symbol) {
            // "S / A" is one company.
            let is_between_letters = at > 0 && size(self.word(at - 1)) == 1 && size(self.word(at + 1)) == 1;
            let separator = separator_of(word.chars().next()?);
            return (word != "/" || !is_between_letters).then_some((at + 1, separator));
        }
        self.phrase(at).map(|next| (next, Separator::Person))
    }

    /// "representado por seu sócio", "na pessoa de", "sua esposa", "et al.": the token after it.
    fn phrase(&self, at: usize) -> Option<usize> {
        let words = [self.word(at), self.word(at + 1), self.word(at + 2)];
        match words {
            ["et", "al", _] | ["neste", "ato", _] => return Some(at + 2),
            ["na", "pessoa", "de" | "do" | "da"] => return Some(self.relation(at + 3, RELATIVES).unwrap_or(at + 3)),
            _ => {}
        }
        let stem = words[0].trim_end_matches('s').trim_end_matches(['o', 'a']);
        if SPEAKS_FOR.contains(&stem) {
            // "representado(a) por"
            let by = if words[1] == "(" { at + 4 } else { at + 1 };
            let is_by = BY.contains(&self.word(by));
            return is_by.then(|| self.relation(by + 1, RELATIVES).unwrap_or(by + 1));
        }
        if OWN.contains(&words[0]) {
            return self.relation(at, RELATIVES);
        }
        // "Casa da Mulher" is one name.
        let follows_separator = at > 0 && matches!(self.word(at - 1), "e" | "," | "(" | "&" | "+" | "-" | "/");
        follows_separator.then(|| self.relation(at, "")).flatten()
    }

    /// "sua esposa", "seu representante legal": the token after it. `None` when no relation stands here.
    fn relation(&self, at: usize, relatives: &str) -> Option<usize> {
        let first = at + usize::from(OWN.contains(&self.word(at)));
        let is_relation = |word: &str| is_in(SPOUSES, word) || is_in(relatives, word);
        let count = (first..self.tokens.len())
            .take_while(|&index| is_relation(self.word(index)))
            .count();
        (count > 0).then_some(first + count)
    }

    /// Symbols that touch a word: "João Lima/Ana Reis", "Lima- Ana".
    fn symbols_inside(&mut self, at: usize) {
        let token = self.tokens[at].range.clone();
        let text = self.text;
        for (offset, symbol) in text[token.clone()].char_indices().filter(|(_, char)| is_symbol(*char)) {
            let position = token.start + offset;
            let last = self.cuts.last().map_or(0, |cut| cut.range.end);
            let left = &text[last.max(token.start)..position];
            let right = &text[position + symbol.len_utf8()..token.end];
            if folded(left) == "c" && symbol == '/' && size(right) > 1 {
                self.cut(position - left.len()..position + 1, Separator::Person);
            } else if self.separates(at, symbol, (&text[last..position], left, right)) {
                self.cut(position..position + symbol.len_utf8(), separator_of(symbol));
            }
        }
    }

    /// Whether two names meet at the symbol. "S/A", "C&A", "Maria-José" and "0001/2026" stay whole. `before` is the text
    /// since the last separator, `left` and `right` are the parts of the same token.
    fn separates(&self, at: usize, symbol: char, (before, left, right): (&str, &str, &str)) -> bool {
        if left.is_empty() || right.is_empty() {
            let previous = if left.is_empty() && at > 0 {
                self.word(at - 1)
            } else {
                left
            };
            let next = if right.is_empty() { self.word(at + 1) } else { right };
            return size(previous) > 1 || size(next) > 1;
        }
        let right = right.split(symbol).next().unwrap_or_default();
        let has_letter = left.contains(char::is_alphabetic) || right.contains(char::is_alphabetic);
        // "João Lima/J. Reis"
        let is_initial = size(right) == 1 && right.ends_with('.') && size(left) > 1;
        symbol != '-' && has_letter && size(before) > 1 && (size(right) > 1 || is_initial)
    }
}

#[cfg(test)]
mod tests;
