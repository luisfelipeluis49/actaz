//! What a person answers for one note, and what the provider asks for it (#459, ADR 0086).

use laravel::time::ToSpan;
use laravel::time::civil::Date;
use serde::Serialize;

use super::contract::EmissionCheck;
use super::fixed_iss::{FixedIssForm, FixedIssQuestion};

/// Answers for this one note. They are kept only inside the signed request.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct NoteAnswers {
    /// Day of the service (`YYYY-MM-DD`) as a person typed it. ActaZ never proposes one.
    pub service_date: Option<String>,
    pub fixed_iss_form: Option<FixedIssForm>,
}

/// The days a person may type.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ServiceDateQuestion {
    pub first: String,
    pub last: String,
    /// The month of the invoice is over, so today cannot be the day of the service.
    pub required: bool,
}

/// What the preview asks and warns about before a person confirms this note.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct NoteQuestions {
    pub service_date: Option<ServiceDateQuestion>,
    pub fixed_iss: Option<FixedIssQuestion>,
    /// The note would come after the legal term.
    pub late_notice: Option<String>,
}

impl<'a> EmissionCheck<'a> {
    pub(super) fn with_answers(self, answers: &'a NoteAnswers) -> Self {
        Self {
            service_date: answers.service_date.as_deref(),
            fixed_iss_form: answers.fixed_iss_form,
            ..self
        }
    }

    /// The typed day, or today while the month of the invoice is not over. `None` when a person still has to say it.
    pub(super) fn service_day(&self) -> Option<&'a str> {
        let month_is_over = self.competence_date.get(..7) < self.issue_date.get(..7);
        self.service_date.or((!month_is_over).then_some(self.issue_date))
    }

    /// The days of the month of the invoice until today. `None` for a month that has not started.
    pub(super) fn service_date_question(&self) -> Option<ServiceDateQuestion> {
        let first = self.competence_date.parse::<Date>().ok()?.first_of_month();
        let today = self.issue_date.parse::<Date>().ok()?;
        let last = first.last_of_month();
        (first <= today).then(|| ServiceDateQuestion {
            first: first.to_string(),
            last: last.min(today).to_string(),
            required: last < today,
        })
    }
}

/// `date` some days later, as `YYYY-MM-DD`.
pub(super) fn days_after(date: &str, days: i64) -> Option<String> {
    let date = date.parse::<Date>().ok()?;
    date.checked_add(days.days()).ok().map(|day| day.to_string())
}

/// One day of the month after `date`.
pub(super) fn day_of_next_month(date: &str, day: i8) -> Option<String> {
    let next = date
        .parse::<Date>()
        .ok()?
        .first_of_month()
        .checked_add(1.month())
        .ok()?;
    next.with().day(day).build().ok().map(|day| day.to_string())
}
