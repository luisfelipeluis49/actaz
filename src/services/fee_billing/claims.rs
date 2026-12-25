//! Fees charged beside the invoices (#519, ADR 0099): by a fee event, or kept from the client's money in a statement.
//! Both are taken off the month or instalment they stand for.
use laravel::time::civil::Date;
use serde::Serialize;

use super::book::{Due, FeeBook, Source};
use super::month::Month;
use crate::support::money::Money;

/// What a person said that the amount stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventTarget {
    Fee(Source),
    /// An amount of its own, beside the monthly and the fixed fee.
    Apart,
}

impl EventTarget {
    /// `mes:<yyyy-mm>`, `parcela:<id>` or `nenhum`.
    pub fn code(self) -> String {
        match self {
            Self::Fee(Source::Month(month)) => format!("mes:{}", month.code()),
            Self::Fee(Source::Instalment(id)) => format!("parcela:{id}"),
            Self::Apart => "nenhum".to_owned(),
        }
    }

    pub fn parse(code: &str) -> Option<Self> {
        if code == "nenhum" {
            return Some(Self::Apart);
        }
        let source = match code.split_once(':')? {
            ("mes", month) => Source::Month(Month::parse(month)?),
            ("parcela", id) => Source::Instalment(id.parse().ok()?),
            _ => return None,
        };
        Some(Self::Fee(source))
    }

    /// From the columns of `case_fee_events` and `client_fund_statement_fees`.
    pub(crate) fn stored(kind: Option<&str>, month: Option<Date>, instalment: Option<i64>) -> Option<Self> {
        match kind? {
            "mes" => month.map(|day| Self::Fee(Source::Month(Month::of(day)))),
            "parcela" => instalment.map(|id| Self::Fee(Source::Instalment(id))),
            _ => Some(Self::Apart),
        }
    }

    /// The other way around.
    pub(crate) fn columns(self) -> (&'static str, Option<Date>, Option<i64>) {
        match self {
            Self::Fee(Source::Month(month)) => ("mes", Some(month.first_day()), None),
            Self::Fee(Source::Instalment(id)) => ("parcela", None, Some(id)),
            Self::Apart => ("nenhum", None, None),
        }
    }
}

/// Where money of an agreed fee was charged outside of the invoices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChargedBy {
    /// A fee event that has a receivable.
    Event,
    /// A fee kept from the client's money, without a title.
    Statement,
}

#[derive(Debug, Clone)]
pub struct Claim {
    pub by: ChargedBy,
    pub on: Date,
    pub amount_cents: i64,
    /// `None` when nobody said it.
    pub target: Option<EventTarget>,
}

impl Claim {
    fn is_for(&self, source: Source) -> bool {
        self.target == Some(EventTarget::Fee(source))
    }

    /// An event of February can stand for January, and hardly for March.
    fn may_be_for(&self, source: Source) -> bool {
        let near = match source {
            Source::Month(month) => month <= Month::of(self.on),
            Source::Instalment(_) => true,
        };
        self.target.is_none() && near
    }

    fn note(&self, source: Source) -> Option<String> {
        let day = self.on.strftime("%d/%m/%Y");
        let amount = Money::brl(self.amount_cents).format_pt_br();
        if self.is_for(source) {
            let by = match self.by {
                ChargedBy::Event => "em um evento de honorários",
                ChargedBy::Statement => "retidos do dinheiro do cliente na prestação de contas",
            };
            return Some(format!(
                "{amount} já cobrados em {day}, {by}. Aqui está só o que falta."
            ));
        }
        self.may_be_for(source).then(|| match self.by {
            ChargedBy::Event => format!(
                "O evento de honorários de {day}, de {amount}, não diz a que mês ou parcela se refere. \
                 Confira se já é este valor e responda nos honorários do processo."
            ),
            ChargedBy::Statement => format!(
                "A prestação de contas de {day} reteve {amount} de honorários e não diz a que mês ou parcela se \
                 referem. Confira se já é este valor e responda na prestação de contas."
            ),
        })
    }
}

/// A choice in the question "a que mês ou parcela este valor se refere?".
#[derive(Debug, Clone, Serialize)]
pub struct SourceView {
    /// See [`EventTarget::code`].
    pub target: String,
    pub description: String,
    /// Who agreed it, when that is not the client of the case now. See
    /// [`name_other_clients`](super::name_other_clients).
    #[serde(skip)]
    pub other_client: Option<i64>,
    pub due_on: Option<String>,
    pub amount_cents: String,
}

impl FeeBook {
    pub fn source_views(&self, today: Date) -> Vec<SourceView> {
        let view = |due: Due| SourceView {
            target: EventTarget::Fee(due.source).code(),
            description: due.description,
            other_client: due.client_id.filter(|id| Some(*id) != self.client_id),
            due_on: due.due_on.map(|day| day.to_string()),
            amount_cents: due.amount_cents.to_string(),
        };
        self.open_sources(today).into_iter().map(view).collect()
    }

    /// What events and statements already charged for this month or instalment.
    pub(super) fn charged_cents(&self, source: Source) -> i64 {
        let own = self.claims.iter().filter(|claim| claim.is_for(source));
        own.map(|claim| claim.amount_cents).sum()
    }

    pub(super) fn claim_notes(&self, source: Source) -> Vec<String> {
        self.claims.iter().filter_map(|claim| claim.note(source)).collect()
    }

    /// A contractual event of this case must say what it stands for, and so must a fee kept from the client's money.
    pub fn asks_events(&self) -> bool {
        self.bills_months() || self.bills_instalments()
    }
}
