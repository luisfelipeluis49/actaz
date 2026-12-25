//! Fee events beside the invoices (#519, ADR 0099): both make a receivable, and one month or instalment takes only one.
use laravel::time::civil::Date;

use super::book::{FeeBook, Source};
use super::month::Month;
use crate::support::money::Money;

/// What a person said that the amount of an event stands for.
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

    /// From the columns of `case_fee_events`.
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

/// A fee event that has a receivable.
#[derive(Debug, Clone)]
pub struct EventClaim {
    pub recognised_on: Date,
    pub amount_cents: i64,
    /// `None` when nobody said it.
    pub target: Option<EventTarget>,
}

impl EventClaim {
    fn is_for(&self, source: Source) -> bool {
        self.target == Some(EventTarget::Fee(source))
    }

    /// An event of February can stand for January, and hardly for March.
    fn may_be_for(&self, source: Source) -> bool {
        let near = match source {
            Source::Month(month) => month <= Month::of(self.recognised_on),
            Source::Instalment(_) => true,
        };
        self.target.is_none() && near
    }

    fn note(&self, source: Source) -> Option<String> {
        let day = self.recognised_on.strftime("%d/%m/%Y");
        let amount = Money::brl(self.amount_cents).format_pt_br();
        if self.is_for(source) {
            return Some(format!(
                "O evento de honorários de {day} já cobra {amount} deste valor."
            ));
        }
        self.may_be_for(source).then(|| {
            format!(
                "O evento de honorários de {day}, de {amount}, não diz a que mês ou parcela se refere. \
                 Confira se já é este valor e responda nos honorários do processo."
            )
        })
    }
}

impl FeeBook {
    /// The events that name this month or instalment charge all of it.
    pub(super) fn is_taken(&self, source: Source, amount_cents: i64) -> bool {
        let own = self.events.iter().filter(|event| event.is_for(source));
        let charged: i64 = own.map(|event| event.amount_cents).sum();
        charged > 0 && charged >= amount_cents
    }

    pub(super) fn event_notes(&self, source: Source) -> Vec<String> {
        self.events.iter().filter_map(|event| event.note(source)).collect()
    }

    /// A contractual event of this case must say what it stands for.
    pub fn asks_events(&self) -> bool {
        self.bills_months() || self.bills_instalments()
    }
}
