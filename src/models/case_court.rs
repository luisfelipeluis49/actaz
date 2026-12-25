//! Which court calendar a case uses (#519): the court where it is now and the comarca written on it. A place adds its
//! city holidays, and each one moves a fatal date later, so a name only counts when it is exactly one known place.
//! Otherwise the form asks once, and the answer stays in `calendar_ref`.

use crate::models::LegalCase;
use crate::models::court::{Court, CourtUnit, choose_unit};
use crate::models::deadline_workflow::invalid;
use crate::models::place_names::{cities_in, city_of, is_place, place_name, words};
use crate::support::deadlines::CourtRef;
use crate::support::plain_text::fold;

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

pub const UNREADABLE_COURT: &str = "Não foi possível ler o número deste processo, que diz qual é o tribunal. Informe o \
     tribunal no prazo ou fale com o suporte.";

/// No key opens the number, and nothing else on the case says which court it is in (#519). As an error it is the one of
/// the field.
#[derive(Debug)]
pub struct UnreadableCourt;

impl From<UnreadableCourt> for laravel::Error {
    fn from(UnreadableCourt: UnreadableCourt) -> Self {
        invalid("court_ref", UNREADABLE_COURT)
    }
}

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

    /// A case that is not in its comarca has no place there: nobody is asked, and an older answer does not count.
    pub fn place_of(&self, legal_case: &LegalCase) -> CasePlace {
        let court = self.tribunal_of(legal_case);
        let row = self.row_of(&court).filter(|_| runs_in_the_comarca(legal_case));
        let Some(row) = row else {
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

    /// The place of a case for a count. When no key opens the number, only the court written on the case can tell it, and
    /// without one the count is refused: the calendar of another court gives another fatal date (#519).
    pub fn place_to_count(&self, legal_case: &LegalCase) -> Result<CasePlace, UnreadableCourt> {
        let place = self.place_of(legal_case);
        let untold = place.court == CourtRef::unknown() && !is_at_a_superior_court(legal_case);
        if untold && legal_case.has_unreadable_text() {
            return Err(UnreadableCourt);
        }
        Ok(place)
    }

    /// Where an act of `organ` runs, in the tribunal of the case: the place of the case, or no place. A câmara sits at
    /// the seat of the tribunal, and a vara of another comarca, as in a carta precatória, has other holidays.
    pub fn place_of_act(&self, place: &CourtRef, organ: Option<&str>) -> CourtRef {
        let elsewhere = !sits_in_a_comarca(organ) || organ.is_some_and(|organ| self.names_another_place(place, organ));
        if elsewhere {
            return CourtRef {
                unit: None,
                ..place.clone()
            };
        }
        place.clone()
    }

    /// Whether an organ names the comarca of this reference, as in "2ª Vara Cível de Santos".
    pub fn names_unit(&self, court: &CourtRef, organ: &str) -> bool {
        let state = self.row_of(court).map(state_of).unwrap_or_default();
        let city = self.unit_name(court).and_then(|name| city_of(name, &state));
        city.is_some_and(|city| sits_in_a_comarca(Some(organ)) && !cities_in(organ, &[city]).is_empty())
            && !self.names_another_place(court, organ)
    }

    fn names_another_place(&self, place: &CourtRef, organ: &str) -> bool {
        let Some(row) = self.row_of(place) else {
            return false;
        };
        let state = state_of(row);
        let own = self.unit_name(place).and_then(|name| city_of(name, &state));
        let cities: Vec<String> = self
            .units_of(row)
            .filter_map(|unit| city_of(&unit.name, &state))
            .collect();
        // The name of the tribunal may have the one of its seat.
        let organ = fold(organ).replace(&fold(&row.name), " ");
        cities_in(&organ, &cities)
            .into_iter()
            .any(|city| Some(city) != own.as_deref())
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

    /// The tribunal of a reference, with or without a unit.
    fn row_of(&self, court: &CourtRef) -> Option<&Court> {
        self.courts.iter().find(|row| reference(row).same_tribunal(court))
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

    /// The one place of the court with the name written on the case.
    fn written_place(&self, legal_case: &LegalCase, row: &Court) -> Option<&CourtUnit> {
        if !same_state(legal_case, row) {
            return None;
        }
        let state = state_of(row);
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

fn state_of(row: &Court) -> String {
    row.state.as_deref().map(fold).unwrap_or_default()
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

/// The court of a deadline: the explicit `J.TR[/unit]` reference, else the calendar of the case. The case is read
/// through `LegalCase::text`, since a sealed case's number is encrypted (#28).
pub async fn court_for(explicit: Option<&str>, legal_case: &LegalCase) -> laravel::Result<CourtRef> {
    Ok(readable_court_for(explicit, legal_case).await??)
}

async fn readable_court_for(
    explicit: Option<&str>,
    legal_case: &LegalCase,
) -> laravel::Result<Result<CourtRef, UnreadableCourt>> {
    if let Some(court) = explicit.and_then(CourtRef::parse) {
        return Ok(Ok(court));
    }
    let place = CourtDirectory::load().await?.place_to_count(legal_case);
    Ok(place.map(|place| place.court))
}

pub async fn place_of(legal_case: &LegalCase) -> laravel::Result<CasePlace> {
    Ok(CourtDirectory::load().await?.place_of(legal_case))
}

/// The answer to "where does this case run?": a unit of its court, or the bare court when the place is not listed. `None`
/// without an answer, and for a case that is not in its comarca: nobody is asked there, so the field is an old one.
pub async fn answered_place(legal_case: &LegalCase, code: Option<&str>) -> laravel::Result<Option<CourtRef>> {
    let code = code.map(str::trim).filter(|code| !code.is_empty());
    let Some(code) = code.filter(|_| runs_in_the_comarca(legal_case)) else {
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
/// case already says. The inner error is only that of a number that cannot be read: a page may say it in its own way.
pub async fn court_of_form(
    explicit: Option<&str>,
    place: Option<&str>,
    legal_case: &LegalCase,
) -> laravel::Result<Result<CourtRef, UnreadableCourt>> {
    match answered_place(legal_case, place).await? {
        Some(place) if explicit.is_none() => Ok(Ok(place)),
        _ => readable_court_for(explicit, legal_case).await,
    }
}

/// What the answer about the comarca was given for. When one of these changes, the case is in another place.
pub fn place_facts(legal_case: &LegalCase) -> impl PartialEq + use<> {
    (
        legal_case.text().case_number,
        legal_case.court.clone(),
        legal_case.district.clone(),
        legal_case.state.clone(),
        legal_case.instance.clone(),
        runs_in_the_comarca(legal_case),
    )
}
