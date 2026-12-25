//! What the frequent opposing parties of the firm change in a check (ADR 0025).

use std::collections::{BTreeSet, HashSet};

use laravel::crypt;

use crate::models::User;
use crate::support::br_documents::parse_cnpj;

use super::super::Report;
use super::super::candidates::Source;
use super::super::disclose::visible_silenced;
use super::super::frequent::{FrequentNote, Marks, Offer, Reading, Silenced, kind_without};
use super::super::matching::{MatchKind, Name};
use super::super::party_names::names_one;
use super::super::subject::Party;
use super::{OwnParty, Screener, names_of};

/// An opposing party of the subject that holds a marked name.
pub(super) struct PartyMarks {
    rest: Vec<Name>,
    marks: BTreeSet<i64>,
    /// The name and the mark that the CNPJ of the party stands for.
    by_document: Option<(String, i64)>,
}

/// What a mark of the party may take over from its document.
pub(super) enum OwnDocument {
    Company(Option<String>),
    /// A CPF, or a number that no key opens: it may be one. Nothing of this party can be marked.
    Person,
}

pub(super) enum Verdict {
    Shown(MatchKind, Vec<Offer>),
    /// Nothing but these marked parties is common.
    Silent(BTreeSet<i64>),
}

pub(super) fn own_party(party: Party, marks: &Marks, with_similar: bool) -> OwnParty {
    let by_document = marks
        .of_document(party.document_index.as_deref())
        .filter(|_| names_one(&party.text))
        .and_then(|id| party.name_keys.first().map(|key| (key.clone(), id)));
    let reading = (!party.name_keys.is_empty()).then(|| marks.read(&party.text, by_document.as_ref()));
    let marked = reading
        .filter(|reading| !reading.marks.is_empty())
        .map(|reading| PartyMarks {
            rest: names_of(reading.rest, with_similar),
            marks: reading.marks,
            by_document,
        });
    OwnParty {
        id: party.id,
        names: names_of(party.name_keys, with_similar),
        document: own_document(party.document.as_deref()),
        document_index: party.document_index,
        text: party.text,
        marked,
    }
}

fn own_document(stored: Option<&str>) -> OwnDocument {
    let Some(stored) = stored else {
        return OwnDocument::Company(None);
    };
    match crypt::decrypt_string(stored)
        .ok()
        .and_then(|digits| parse_cnpj(&digits))
    {
        Some(cnpj) => OwnDocument::Company(Some(cnpj)),
        None => OwnDocument::Person,
    }
}

/// What a match becomes under the marks. Only an opposing party against the opposing party of a registered case changes:
/// everywhere else the warning comes as before.
pub(super) fn verdict(
    marks: &Marks,
    source: Source,
    party: Option<&OwnParty>,
    text: Option<&str>,
    others: &[Name],
    found: MatchKind,
    with_similar: bool,
) -> Verdict {
    let (Source::CaseOpponent, Some(party), Some(text)) = (source, party, text) else {
        return Verdict::Shown(found, Vec::new());
    };
    let kind = match &party.marked {
        None => found,
        Some(mine) => {
            let theirs = marks.read(text, mine.by_document.as_ref());
            let silent = silent_marks(mine, &theirs);
            let theirs_rest = names_of(theirs.rest, with_similar);
            match kind_without(&party.names, &mine.rest, others, &theirs_rest) {
                None => return Verdict::Silent(silent),
                Some(_) if found == MatchKind::SimilarName => found,
                Some(left) => left,
            }
        }
    };
    let offers = match &party.document {
        OwnDocument::Company(cnpj) if kind == MatchKind::ExactName => {
            marks.offers(&party.text, others, cnpj.as_deref())
        }
        _ => Vec::new(),
    };
    Verdict::Shown(kind, offers)
}

/// The marked parties that both sides name.
fn silent_marks(mine: &PartyMarks, theirs: &Reading) -> BTreeSet<i64> {
    let by_document = mine.by_document.as_ref().map(|(_, id)| *id);
    let shared: BTreeSet<_> = mine
        .marks
        .iter()
        .copied()
        .filter(|id| theirs.marks.contains(id) || by_document == Some(*id))
        .collect();
    if shared.is_empty() { mine.marks.clone() } else { shared }
}

impl Screener<'_> {
    /// One line for each marked party of the subject, with the cases that the reader may see and that gave no warning.
    pub(super) async fn add_notes(
        &self,
        report: &mut Report,
        actor: &User,
        initially_visible: &HashSet<i64>,
        redact_sealed: bool,
    ) -> laravel::Result<()> {
        let marked = self.parties.iter().filter_map(|party| party.marked.as_ref());
        let marks: BTreeSet<i64> = marked.flat_map(|party| party.marks.iter().copied()).collect();
        if marks.is_empty() {
            return Ok(());
        }
        let firm_id = self.subject.firm_id();
        let cases: Vec<&Silenced> =
            visible_silenced(firm_id, actor, &self.silenced, initially_visible, redact_sealed).await?;
        let sealed = cases.iter().filter(|case| case.sealed).map(|case| case.case_id);
        report.sealed_disclosures.extend(sealed);
        for id in marks {
            let Some(name) = self.marks.name(id) else {
                continue;
            };
            report.frequent.push(FrequentNote {
                name: name.to_owned(),
                cases: cases.iter().filter(|case| case.marks.contains(&id)).count(),
            });
        }
        Ok(())
    }
}
