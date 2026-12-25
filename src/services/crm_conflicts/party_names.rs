//! The people in an opposing party, which is free text: "Banco Aurora S.A.; João Lima e outros" (ADR 0025).
//!
//! A name that is not found here is a silent miss, so a doubtful separator splits, and the text around it is kept too.

use std::ops::Range;

use scanner::{Cut, Separator, cuts_of};

use super::matching::normalize_name;
use super::party_words::{is_company_end, is_somebody, stands_alone};

mod scanner;
#[cfg(test)]
mod tests;

/// The names to compare: the whole text first (`key` when it is stored), then each person in it. Empty when the text names
/// nobody.
pub(super) fn party_names(text: &str, key: Option<String>) -> Vec<String> {
    let whole = key.unwrap_or_else(|| normalize_name(text));
    if !is_somebody(text, &whole) {
        return Vec::new();
    }
    let mut names = Names::new(text, person_names(whole));
    names.split_all();
    names.found
}

/// The names that stay when the marked parties are cut out of the text: what "Banco Aurora e outros" or "Banco Aurora;
/// João Lima" still name beside a marked "Banco Aurora". Every name when nothing in the text is marked.
pub(super) fn names_without(text: &str, mut is_marked: impl FnMut(&str) -> bool) -> Vec<String> {
    let whole = normalize_name(text);
    let mut marked: Vec<_> = segments(text)
        .into_iter()
        .filter(|range| is_marked(&normalize_name(&text[range.clone()])))
        .collect();
    if is_marked(&whole) {
        return Vec::new();
    }
    if marked.is_empty() {
        return party_names(text, None);
    }
    marked.sort_by_key(|range| range.start);
    let rest = cut_out(text, &marked);
    // The whole of what is left is no name: it is only what stood around the marked ones.
    let mut names = Names::new(&rest, Vec::new());
    names.split_all();
    names.found
}

/// The pieces of the text that are compared as a name of their own, the whole text first.
pub(super) fn segments(text: &str) -> Vec<Range<usize>> {
    let mut names = Names::new(text, Vec::new());
    names.split_all();
    std::iter::once(0..text.len()).chain(names.ranges).collect()
}

/// The text with each of the ranges replaced by a separator. They are in the order of their starts and may overlap.
fn cut_out(text: &str, ranges: &[Range<usize>]) -> String {
    let mut rest = String::new();
    let mut end = 0;
    for range in ranges {
        if range.start >= end {
            rest.push_str(&text[end..range.start]);
            rest.push(';');
        }
        end = end.max(range.end);
    }
    rest.push_str(&text[end..]);
    rest
}

/// Whether the text names one party: a document beside it can then only be theirs. "Serviços" in "Aurora Comércio e
/// Serviços" is no second one.
pub(super) fn names_one(text: &str) -> bool {
    let cuts = cuts_of(text);
    let parties = pieces(0..text.len(), &cuts, |_| true).into_iter().filter(|(piece, _)| {
        let name = normalize_name(&text[piece.clone()]);
        is_somebody(&text[piece.clone()], &name) && stands_alone(&name)
    });
    parties.count() <= 1
}

/// Whether the text is a list of separate entries: nobody is named "Banco Aurora; João Lima".
pub(super) fn is_list(text: &str) -> bool {
    let entries = [Separator::List, Separator::Item];
    cuts_of(text).iter().any(|cut| entries.contains(&cut.separator))
}

/// One normalized name, and the same without its title: a contact or a party "Espólio de João Lima" is João Lima too.
pub(super) fn person_names(name: String) -> Vec<String> {
    let mut person = name.as_str();
    while let Some(rest) = TITLES.iter().find_map(|title| person.strip_prefix(title)) {
        person = rest;
    }
    let person = (person.len() < name.len()).then(|| person.to_owned());
    [Some(name), person].into_iter().flatten().collect()
}

struct Names<'t> {
    text: &'t str,
    found: Vec<String>,
    /// Every piece that was looked at, kept as a name or not.
    ranges: Vec<Range<usize>>,
}

/// Words before a name that belong to the matter and not to the person.
const TITLES: [&str; 22] = [
    "espolio de ",
    "espolio do ",
    "espolio da ",
    "herdeiro de ",
    "herdeira de ",
    "herdeiros de ",
    "herdeiros do ",
    "herdeiros da ",
    "sucessores de ",
    "sucessores do ",
    "sucessores da ",
    "massa falida de ",
    "massa falida da ",
    "massa falida do ",
    "massa falida ",
    "sr ",
    "sra ",
    "srta ",
    "dr ",
    "dra ",
    "exmo ",
    "exma ",
];

impl<'t> Names<'t> {
    fn new(text: &'t str, found: Vec<String>) -> Self {
        Self {
            text,
            found,
            ranges: Vec::new(),
        }
    }

    fn split_all(&mut self) {
        let cuts = cuts_of(self.text);
        if !cuts.is_empty() {
            let strongest = &[Separator::List, Separator::Item, Separator::Person];
            self.split(0..self.text.len(), &cuts, strongest);
        }
    }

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
        let joints: Vec<_> = cuts.iter().filter(|cut| cut.separator != Separator::Detail).collect();
        let singles = pieces(range, cuts, |cut| cut.separator != Separator::Detail);
        for (index, (piece, _)) in singles.iter().enumerate() {
            let beside = |separator| {
                let mut around = joints[index.saturating_sub(1)..joints.len().min(index + 1)].iter();
                around.any(|cut| cut.separator == separator)
            };
            let (joint, ampersand) = (beside(Separator::Joint), beside(Separator::Ampersand));
            self.add(piece.clone(), |name| {
                name.len() > 1 && (!joint || stands_alone(name)) && (!ampersand || !is_company_end(name))
            });
            self.split_details(piece.clone(), cuts);
            for (last, _) in singles.iter().skip(index + 1).take(2) {
                self.add(piece.start..last.end, |_| true);
                self.split_details(piece.start..last.end, cuts);
            }
        }
    }

    /// "João Lima brasileiro" is João Lima. "Café Brasileiro" was compared whole before.
    fn split_details(&mut self, range: Range<usize>, cuts: &[Cut]) {
        let is_detail = |cut: &Cut| cut.separator == Separator::Detail && range.contains(&cut.range.start);
        if !cuts.iter().any(is_detail) {
            return;
        }
        let details = pieces(range.clone(), cuts, is_detail);
        for (index, (piece, _)) in details.iter().enumerate() {
            self.add(piece.clone(), |name| name.len() > 1 && stands_alone(name));
            // "João Lima contra Café Brasileiro"
            for (last, _) in details.iter().skip(index + 1).take(2) {
                self.add(piece.start..last.end, stands_alone);
            }
        }
    }

    fn add(&mut self, range: Range<usize>, is_kept: impl Fn(&str) -> bool) {
        self.ranges.push(range.clone());
        let text = &self.text[range];
        let name = normalize_name(text);
        if !is_somebody(text, &name) || !is_kept(&name) {
            return;
        }
        for name in person_names(name) {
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
