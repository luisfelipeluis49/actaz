//! Finds what separates two people in the text of an opposing party (ADR 0025).

use std::ops::Range;

use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use super::super::party_words::is_list_number;

/// What stands between two people, the strongest first.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Separator {
    /// `;`, `|` or a line break.
    List,
    /// "1)", "2.", "a)".
    Item,
    /// `,`, `/`, a bracket, "e/ou", "vs", "representado por", "CPF 123.456.789-00".
    Person,
    /// Also part of many company names: "Souza & Cia".
    Ampersand,
    /// "e", "ou", " - ", "+", " x ": "Comércio e Serviços Aurora".
    Joint,
    /// "brasileiro", "contra", "sua esposa" and a full stop: they may belong to a name, so the text around them is compared first.
    Detail,
}

pub(super) struct Cut {
    pub(super) range: Range<usize>,
    pub(super) separator: Separator,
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
        ',' | ':' | '(' | ')' | '[' | ']' | '\t' => Some(Separator::Person),
        _ => None,
    }
}

/// The slash of "123.456.789-00/Ana Reis" and the last one of "123.456/SP/Ana Reis".
fn ends_a_number(before: &str, rest: &str) -> bool {
    let Some(after) = rest.strip_prefix(['/', '\\']) else {
        return false;
    };
    let is_name = after.chars().take_while(|char| char.is_alphabetic()).count() > 2;
    let letters = before.chars().filter(|char| char.is_alphabetic()).count();
    is_document(before) || (is_name && digits(before) > 4 && letters < 3)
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
        if punctuation(char).is_some() || ends_a_number(&text[start..at], &text[at..]) {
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
    matches!(char, '/' | '\\' | '&' | '+' | '-' | '–' | '—')
}

fn separator_of(symbol: char) -> Separator {
    match symbol {
        '/' | '\\' => Separator::Person,
        '&' => Separator::Ampersand,
        _ => Separator::Joint,
    }
}

/// What stands before the name of another person. `*` is any ending of gender and number, "de" is also "do" and "da", and
/// "por" is also "pelo" and "pela".
const PHRASES: &[&str] = &[
    "et al",
    "neste ato",
    "representad* por",
    "presentad* por",
    "assistid* por",
    "substituid* por",
    "rep por",
    "repr por",
    "na pessoa de",
    "em face de",
    "bem como",
    "assim como",
    "junto com",
    "juntamente com",
    "esposa de",
    "esposo de",
    "viuva de",
    "viuvo de",
    "filho de",
    "filha de",
    "sucessor de",
    "sucessora de",
    "sucedid* por",
    "incorporad* por",
    "atual denominacao de",
    "nova denominacao de",
    "antiga denominacao de",
    "antiga denominacao",
    "nome fantasia",
    "tambem conhecid* como",
    "com sede",
];
const OF: [&str; 5] = ["de", "do", "da", "dos", "das"];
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

/// Civil status, nationality and "residente", without their endings.
const STATUS: [&str; 10] = [
    "brasileir",
    "casad",
    "solteir",
    "viuv",
    "divorciad",
    "separad",
    "falecid",
    "aposentad",
    "residente",
    "domiciliad",
];

/// Short forms of four letters or more: the dot after them ends no sentence.
const SHORT_FORMS: &str = "ltda eireli prof profa srta exmo exma ilmo ilma assoc assist comerc constr transp distr distrib \
    serv repres depto empr engo enga desa adva advs";

/// Words between "CPF" and its number: "inscrito no CPF/MF sob o nº 123.456.789-00".
const LINKS: &str = "no na do da de sob o a n n° numero num nro mf ssp cedula identidade documento registro";

fn stem(word: &str) -> &str {
    word.trim_end_matches('s').trim_end_matches(['o', 'a'])
}

fn digits(text: &str) -> usize {
    text.bytes().filter(u8::is_ascii_digit).count()
}

/// "123.456.789-00", "12.345.678/0001-90", also with letters as in a CNPJ since 2026.
fn is_document(word: &str) -> bool {
    let is_part = |char: char| char.is_ascii_alphanumeric() || matches!(char, '.' | '-' | '/');
    word.len() > 10 && digits(word) > 6 && matches!(size(word), 11 | 14) && word.chars().all(is_part)
}

/// The words that announce a document number: "CPF", "CPF/MF" and "CPF123…", not the company "CPFL".
fn is_label(word: &str) -> bool {
    let mut labels = ["cpf", "cnpj", "c.p.f", "c.n.p.j"].iter();
    labels.any(|label| {
        let rest = word.strip_prefix(label);
        rest.is_some_and(|rest| !rest.starts_with(char::is_alphabetic))
    })
}

/// The same, for documents whose name may also be part of a company: "RG Transportes".
fn is_card(word: &str) -> bool {
    let name = word.split(['/', '-']).next();
    matches!(
        name,
        Some("rg" | "r.g" | "oab" | "o.a.b" | "o.a.b." | "cnh" | "ctps" | "rne" | "cin")
    )
}

fn is_holder(word: &str) -> bool {
    matches!(stem(word), "inscrit" | "portador")
}

struct Scanner<'t> {
    text: &'t str,
    tokens: Vec<Token>,
    cuts: Vec<Cut>,
}

/// Everything that separates two people, in the order of the text.
pub(super) fn cuts_of(text: &str) -> Vec<Cut> {
    let (tokens, cuts) = (tokens(text), Vec::new());
    let mut scanner = Scanner { text, tokens, cuts };
    let mut at = 0;
    while at < scanner.tokens.len() {
        at = scanner.read(at);
    }
    scanner.cuts
}

impl Scanner<'_> {
    /// Reads one separator or one word, and says where the next one begins.
    fn read(&mut self, at: usize) -> usize {
        let start = self.tokens[at].range.start;
        if let Some((next, end)) = self.item(at) {
            self.cut(start..end, Separator::Item);
            if end < self.tokens[next - 1].range.end {
                self.symbols_inside(at);
            }
            return next;
        }
        if let Some((next, separator)) = self.separator(at) {
            let end = self.tokens[next - 1].range.end;
            // "Café Brasileiro. Ana Reis" has two separators in one word.
            let stop = self.full_stop(at).filter(|_| separator == Separator::Detail);
            self.cut(start..stop.unwrap_or(end), separator);
            if let Some(stop) = stop {
                self.cut(stop..end, Separator::Detail);
            }
            return next;
        }
        if let Some((end, next)) = self.phrase(at) {
            self.cut_phrase(at, end, next);
            return next;
        }
        self.symbols_inside(at);
        if let Some(stop) = self.full_stop(at) {
            self.cut(stop..stop + 1, Separator::Detail);
        }
        at + 1
    }

    fn cut(&mut self, range: Range<usize>, separator: Separator) {
        self.cuts.push(Cut { range, separator });
    }

    /// The words from `end` to `next` say who the person is: "sua esposa". They may also begin the name, as in "Mãe Terra
    /// Alimentos".
    fn cut_phrase(&mut self, at: usize, end: usize, next: usize) {
        let start = |index: usize| self.tokens[index].range.start;
        let stop = |index: usize| self.tokens[index - 1].range.end;
        // "Igreja Filho de Deus"
        let is_child = matches!(self.word(at), "filho" | "filha");
        let separator = if is_child { Separator::Detail } else { Separator::Person };
        let phrase = (end > at).then(|| (start(at)..stop(end), separator));
        let relation = (next > end).then(|| (start(end)..stop(next), Separator::Detail));
        for (range, separator) in [phrase, relation].into_iter().flatten() {
            self.cut(range, separator);
        }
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
            "e/ou" | "vs" | "versus" | "c/" | "c/c" | "s/m" | "·" | "*" | "_" | ">" => {
                return Some((at + 1, Separator::Person));
            }
            // A capital "V." is an initial: "João V. Lima".
            "v." if self.text[self.tokens[at].range.clone()].starts_with('v') => {
                return Some((at + 1, Separator::Person));
            }
            _ => {}
        }
        if word.chars().all(is_symbol) {
            // "S / A" is one company.
            let is_between_letters = at > 0 && size(self.word(at - 1)) == 1 && size(self.word(at + 1)) == 1;
            let separator = separator_of(word.chars().next()?);
            return (!matches!(word, "/" | "\\") || !is_between_letters).then_some((at + 1, separator));
        }
        if let Some(next) = self.identity(at) {
            return Some((next, Separator::Person));
        }
        let is_detail = word == "contra" || (STATUS.contains(&stem(word)) && !OF.contains(&self.word(at + 1)));
        is_detail.then_some((at + 1, Separator::Detail))
    }

    /// "CPF 123.456.789-00", "inscrita no CNPJ sob o nº …", "OAB/SP 123.456", or the number alone: the token after it.
    fn identity(&self, at: usize) -> Option<usize> {
        let first = self.word(at);
        if !(is_label(first) || is_card(first) || is_holder(first) || is_document(first)) {
            return None;
        }
        let (mut end, mut count) = (at, 0);
        while end < self.tokens.len() && (end == at || self.belongs_to_identity(end, count)) {
            let word = self.word(end);
            count = if is_label(word) || is_card(word) {
                0
            } else {
                count + digits(word)
            };
            end += 1;
        }
        let run = || (at..end).map(|index| self.word(index));
        // "RG Transportes" is a company.
        let is_known =
            run().any(|word| is_label(word) || is_document(word)) || (is_holder(first) && run().any(is_card));
        (is_known || run().map(digits).sum::<usize>() > 3).then_some(end)
    }

    /// `count` is how many digits the number has before this token: a whole one ends before "123 Milhas".
    fn belongs_to_identity(&self, at: usize, count: usize) -> bool {
        let (before, word, next) = (self.word(at - 1), self.word(at), self.word(at + 1));
        let is_number = digits(word) * 2 >= size(word).max(1) && count < 11;
        let is_mark = matches!(word, ":" | "-") && digits(next) > 0 && count == 0;
        let is_state = word.len() == 2 && (before == "ssp" || is_card(before));
        let is_card_here = is_card(word) && (digits(next) > 0 || next == ":" || is_in(LINKS, next) || next.len() == 2);
        let is_holder_here = is_holder(word) && (is_in(LINKS, next) || is_label(next) || is_card(next));
        let is_link =
            count < 11 && (is_in(LINKS, word) || word.starts_with("ssp/") || (word == "/" && is_in(LINKS, next)));
        is_number
            || is_document(word)
            || is_label(word)
            || is_holder_here
            || is_card_here
            || is_mark
            || is_state
            || is_link
    }

    /// "representado por seu sócio", "na pessoa de", "sua esposa", "et al.": the token after the phrase, and the one after
    /// the relation that follows it.
    fn phrase(&self, at: usize) -> Option<(usize, usize)> {
        let first = *self.word(at).as_bytes().first()?;
        for phrase in PHRASES {
            if phrase.as_bytes()[0] == first
                && let Some(end) = self.phrase_end(at, phrase)
            {
                return Some((end, self.relation(end, RELATIVES).unwrap_or(end)));
            }
        }
        if OWN.contains(&self.word(at)) {
            return self.relation(at, RELATIVES).map(|next| (at, next));
        }
        // "Casa da Mulher" is one name.
        let follows_separator = at > 0 && matches!(self.word(at - 1), "e" | "," | "(" | "&" | "+" | "-" | "/");
        let next = follows_separator.then(|| self.relation(at, "")).flatten()?;
        Some((at, next))
    }

    /// The token after the phrase, when it stands here.
    fn phrase_end(&self, at: usize, phrase: &str) -> Option<usize> {
        let mut index = at;
        for expected in phrase.split(' ') {
            let word = self.word(index);
            let is_here = match (expected, expected.strip_suffix('*')) {
                (_, Some(start)) => stem(word) == start,
                ("de", _) => OF.contains(&word),
                ("por", _) => BY.contains(&word),
                _ => word == expected,
            };
            if !is_here {
                return None;
            }
            // "representado(a) por"
            let has_ending = expected.ends_with('*') && self.word(index + 1) == "(" && self.word(index + 3) == ")";
            index += if has_ending { 4 } else { 1 };
        }
        Some(index)
    }

    /// The dot of "João Lima. Ana Reis", not of "Dr. João", "Av. Brasil" or "Aurora Ltda. e João".
    fn full_stop(&self, at: usize) -> Option<usize> {
        let token = &self.tokens[at];
        let before = self.text[token.range.clone()].strip_suffix('.')?;
        let is_part = |char: char| char.is_alphabetic() || matches!(char, '\'' | '’' | '-');
        let is_word = before.chars().count() >= 4 && before.chars().all(is_part);
        (is_word && at + 1 < self.tokens.len() && !is_in(SHORT_FORMS, &token.word)).then_some(token.range.end - 1)
    }

    /// "sua esposa", "seu representante legal": the token after it. `None` when no relation stands here. In "Filhos de
    /// Gandhi" the word belongs to the name.
    fn relation(&self, at: usize, relatives: &str) -> Option<usize> {
        let first = at + usize::from(OWN.contains(&self.word(at)));
        let is_relation = |word: &str| is_in(SPOUSES, word) || is_in(relatives, word);
        let count = (first..self.tokens.len())
            .take_while(|&index| is_relation(self.word(index)) && !OF.contains(&self.word(index + 1)))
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
            if position < last {
                continue;
            }
            let left = &text[last.max(token.start)..position];
            let right = &text[position + symbol.len_utf8()..token.end];
            if folded(left) == "c" && matches!(symbol, '/' | '\\') && size(right) > 1 {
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
