//! Which court calendar a case uses (#519): the court where it is now and the comarca written on it. A place adds its
//! city holidays, and each one moves a fatal date later, so a name only counts when it is exactly one known place.
//! Otherwise the form asks once, and the answer stays in `calendar_ref`.

use laravel::model::update;
use serde_json::json;

use crate::models::court::{Court, CourtUnit, choose_unit};
use crate::models::deadline_workflow::invalid;
use crate::models::{LegalCase, record_activity};
use crate::support::deadlines::CourtRef;
use crate::support::plain_text::fold;

const PLACE_PREFIXES: [&str; 3] = ["comarca de ", "municipio de ", "subsecao judiciaria de "];
/// The TRT2 names its capital "Município de São Paulo (sede)".
const SEAT_SUFFIX: &str = " (sede)";

const FIRST_INSTANCE_ORGANS: [&str; 9] = [
    "vara", "varas", "foro", "foros", "forum", "juizado", "juizados", "comarca", "upj",
];
const TRIBUNAL_ORGANS: [&str; 9] = [
    "turma",
    "turmas",
    "camara",
    "camaras",
    "recursal",
    "recursais",
    "colegio",
    "gabinete",
    "desembargador",
];

pub struct CasePlace {
    pub court: CourtRef,
    /// The court has places with their own calendar and nobody said which one this case is in.
    pub asks_place: bool,
}

/// The courts and active units, loaded once to place many cases.
pub struct CourtDirectory {
    courts: Vec<Court>,
    units: Vec<CourtUnit>,
}

impl CourtDirectory {
    pub async fn load() -> laravel::Result<Self> {
        Ok(Self {
            courts: Court::all_ordered().await?,
            units: CourtUnit::query().filter(CourtUnit::active.eq(true)).get().await?,
        })
    }

    pub fn place_of(&self, legal_case: &LegalCase) -> CasePlace {
        let court = self.tribunal_of(legal_case);
        let Some(row) = self.row_of(&court) else {
            return CasePlace {
                court,
                asks_place: false,
            };
        };
        if let Some(answered) = self.answered(legal_case, &court, row) {
            return CasePlace {
                court: answered,
                asks_place: false,
            };
        }
        let place = self.written_place(legal_case, row).map(|unit| unit.id.to_string());
        CasePlace {
            asks_place: place.is_none() && self.units_of(row).next().is_some(),
            court: CourtRef { unit: place, ..court },
        }
    }

    /// The tribunal without a unit. A case at a superior court that nobody named has no known court: the holidays of the
    /// tribunal it came from do not count there.
    fn tribunal_of(&self, legal_case: &LegalCase) -> CourtRef {
        let number = legal_case.text().case_number;
        let court = self
            .court_of_act(number.as_deref(), legal_case.court.as_deref())
            .unwrap_or_default();
        if is_at_a_superior_court(legal_case) && !court.is_higher_court() {
            return CourtRef::unknown();
        }
        court
    }

    /// The court where an act was done. A case keeps its CNJ number on appeal to a superior court (Res. CNJ 65/2008), so
    /// a superior court that is named wins over the number. Any other text counts only without a number, when it is the
    /// acronym or the full name of one court.
    pub fn court_of_act(&self, number: Option<&str>, named: Option<&str>) -> Option<CourtRef> {
        let named = named.map(fold).unwrap_or_default();
        self.superior_in(&named)
            .or_else(|| number.and_then(CourtRef::parse))
            .or_else(|| only_one(self.courts.iter().filter(|court| is_name_of(court, &named))))
    }

    /// The superior court a text names, also with one of its organs: "STJ - 5ª Turma".
    fn superior_in(&self, text: &str) -> Option<CourtRef> {
        only_one(self.courts.iter().filter(|court| {
            reference(court).is_higher_court()
                && (words(text).any(|word| word == fold(&court.acronym)) || text.contains(&fold(&court.name)))
        }))
    }

    /// The name of the comarca or unit, when the reference has one.
    pub fn unit_name(&self, court: &CourtRef) -> Option<&str> {
        let id = court.unit.as_deref()?;
        let unit = self.units.iter().find(|unit| unit.id.to_string() == id)?;
        Some(&unit.name)
    }

    fn row_of(&self, court: &CourtRef) -> Option<&Court> {
        let code = court.code()?;
        self.courts.iter().find(|row| row.code() == code)
    }

    fn units_of(&self, row: &Court) -> impl Iterator<Item = &CourtUnit> {
        let court_id = row.id;
        self.units.iter().filter(move |unit| unit.court_id == court_id)
    }

    /// The answer given before, while it is still about this court and the unit is still in use.
    fn answered(&self, legal_case: &LegalCase, court: &CourtRef, row: &Court) -> Option<CourtRef> {
        let answer = legal_case.calendar_ref.as_deref().and_then(CourtRef::parse)?;
        let known = match answer.unit.as_deref() {
            Some(id) => self.units_of(row).any(|unit| unit.id.to_string() == id),
            None => true,
        };
        (known && answer.same_tribunal(court)).then_some(answer)
    }

    /// The one place of the court with the name written on the case. On appeal the deadline runs at the seat of the
    /// tribunal, not in the comarca the case came from, so the text is not used there.
    fn written_place(&self, legal_case: &LegalCase, row: &Court) -> Option<&CourtUnit> {
        if !runs_in_the_comarca(legal_case) || !same_state(legal_case, row) {
            return None;
        }
        let state = row.state.as_deref().map(fold).unwrap_or_default();
        let written = place_name(legal_case.district.as_deref()?, &state);
        if written.is_empty() {
            return None;
        }
        let mut named = self
            .units_of(row)
            .filter(|unit| is_place(&unit.name) && place_name(&unit.name, &state) == written);
        match (named.next(), named.next()) {
            (Some(unit), None) => Some(unit),
            _ => None,
        }
    }
}

fn reference(court: &Court) -> CourtRef {
    CourtRef::parse(&court.code()).unwrap_or_default()
}

fn only_one<'a>(mut courts: impl Iterator<Item = &'a Court>) -> Option<CourtRef> {
    match (courts.next(), courts.next()) {
        (Some(court), None) => Some(reference(court)),
        _ => None,
    }
}

fn is_name_of(court: &Court, text: &str) -> bool {
    fold(&court.acronym) == text || fold(&court.name) == text
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
}

pub fn is_at_a_superior_court(legal_case: &LegalCase) -> bool {
    legal_case.instance.as_deref() == Some("superior")
}

/// Whether the case is in its comarca now. On appeal it is not, whatever the instance field still says.
pub fn runs_in_the_comarca(legal_case: &LegalCase) -> bool {
    let organ = legal_case.court_unit.as_deref();
    matches!(legal_case.instance.as_deref(), None | Some("first"))
        && legal_case.phase.as_deref() != Some("appeal")
        && organ.is_none_or(|organ| sits_in_a_comarca(Some(organ)))
}

/// Whether an organ is one of the first instance. The others (câmara, turma, turma recursal) sit at the seat of the
/// tribunal, where the city holidays of the comarca do not count. An organ nobody knows gives the earlier date.
pub fn sits_in_a_comarca(organ: Option<&str>) -> bool {
    let organ = organ.map(fold).unwrap_or_default();
    let has = |names: &[&str]| words(&organ).any(|word| names.contains(&word));
    has(&FIRST_INSTANCE_ORGANS) && !has(&TRIBUNAL_ORGANS)
}

fn same_state(legal_case: &LegalCase, row: &Court) -> bool {
    match (legal_case.state.as_deref(), row.state.as_deref()) {
        (Some(written), Some(court)) => fold(written) == fold(court),
        _ => true,
    }
}

fn is_place(name: &str) -> bool {
    let name = fold(name);
    PLACE_PREFIXES.iter().any(|prefix| name.starts_with(prefix))
}

/// "Comarca de São Paulo", "São Paulo/SP" and "sao paulo" are the same place. Any other word makes it another name.
fn place_name(text: &str, state: &str) -> String {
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

/// The court of a deadline: the explicit `J.TR[/unit]` reference, else the calendar of the case. The case is read
/// through `LegalCase::text`, since a sealed case's number is encrypted (#28).
pub async fn court_for(explicit: Option<&str>, legal_case: &LegalCase) -> laravel::Result<CourtRef> {
    match explicit.and_then(CourtRef::parse) {
        Some(court) => Ok(court),
        None => Ok(place_of(legal_case).await?.court),
    }
}

pub async fn place_of(legal_case: &LegalCase) -> laravel::Result<CasePlace> {
    Ok(CourtDirectory::load().await?.place_of(legal_case))
}

/// The answer to "where does this case run?": a unit of its court, or the bare court when the place is not listed.
pub async fn answered_place(legal_case: &LegalCase, code: Option<&str>) -> laravel::Result<Option<CourtRef>> {
    let Some(code) = code.map(str::trim).filter(|code| !code.is_empty()) else {
        return Ok(None);
    };
    let court = place_of(legal_case).await?.court;
    match choose_unit(&court, code).await? {
        Some(place) => Ok(Some(place)),
        None => Err(invalid(
            "case_place",
            "Escolha uma comarca ou unidade do tribunal deste processo.",
        )),
    }
}

/// The answer a form gives for the case, to keep it there. `None` when it chose another court for this one deadline, or
/// when the case has its place already: then nobody was asked, and a hidden field changes nothing.
pub async fn new_answer(
    legal_case: &LegalCase,
    code: Option<&str>,
    explicit_court: Option<&str>,
) -> laravel::Result<Option<CourtRef>> {
    let chosen = answered_place(legal_case, code).await?;
    if explicit_court.is_some_and(|court| !court.trim().is_empty()) || !place_of(legal_case).await?.asks_place {
        return Ok(None);
    }
    Ok(chosen)
}

/// The court of a form that may also answer where the case runs: the explicit court wins, then the answer, then what the
/// case already says.
pub async fn court_of_form(
    explicit: Option<&str>,
    place: Option<&str>,
    legal_case: &LegalCase,
) -> laravel::Result<CourtRef> {
    match answered_place(legal_case, place).await? {
        Some(place) if explicit.is_none() => Ok(place),
        _ => court_for(explicit, legal_case).await,
    }
}

/// Keeps the answer on the case, so nobody is asked again.
pub async fn remember_place(legal_case: &mut LegalCase, place: &CourtRef, user_id: i64) -> laravel::Result<()> {
    set_answer(legal_case, place.code(), user_id).await
}

/// The answer on the case, or `None` to take it away: the comarca written on the case decides again.
pub async fn set_answer(legal_case: &mut LegalCase, code: Option<String>, user_id: i64) -> laravel::Result<()> {
    if legal_case.calendar_ref == code {
        return Ok(());
    }
    update!(legal_case {
        calendar_ref: code.clone()
    })
    .await?;
    record_activity(
        Some(legal_case.firm_id),
        Some(user_id),
        "legal_case.calendar_chosen",
        Some("LegalCase"),
        Some(legal_case.id),
        json!({ "calendar_ref": code }),
    )
    .await?;
    Ok(())
}
