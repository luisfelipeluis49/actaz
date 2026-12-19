use laravel::time::civil::Date;

use super::calendar::{CourtRef, NonWorkingDays, is_in_recess};
use super::{
    Calculation, DeadlineError, DeadlineRequest, MAX_WALK_DAYS, NonWorkingKind, NonWorkingReason, StepKind, TrailStep,
    TriggerKind, format_date_br, next_day, plus_days, push_warning,
};

/// Lei 11.419/2006, Art. 5º §3º: "em até 10 (dez) dias corridos contados da data do envio da intimação".
const TACIT_INTIMATION_DAYS: u32 = 10;

/// CPC Art. 231 IX: "o quinto dia útil seguinte à confirmação […] do recebimento da citação realizada por meio
/// eletrônico". Read as the first counted day, so the excluded start day is the 4th business day (earlier reading).
const ELECTRONIC_CITATION_FIRST_COUNTED_DAY: u32 = 5;

#[derive(Clone, Copy)]
pub(super) enum Boundary {
    Start,
    End,
}

impl Boundary {
    fn label(self) -> &'static str {
        match self {
            Self::Start => "dia do começo",
            Self::End => "dia do vencimento",
        }
    }
}

pub(super) struct Walk<'a> {
    pub(super) calendar: &'a dyn NonWorkingDays,
    pub(super) court: &'a CourtRef,
    pub(super) trail: Vec<TrailStep>,
}

fn warn_electronic_citation_reading(calculation: &mut Calculation, fifth: Date) {
    push_warning(
        calculation,
        "electronic_citation_reading",
        format!(
            "Citação eletrônica confirmada (Art. 231, IX, CPC; Res. CNJ 455/2022, Art. 20, §3º-B: \"o prazo \
                 para resposta começa a correr no quinto dia útil seguinte à confirmação\"): o 5º dia útil após a \
                 confirmação ({}) foi tratado como o primeiro dia contado (leitura mais cedo). Pela leitura literal \
                 do Art. 231, IX, com o Art. 224, o 5º dia útil seria o dia do começo, excluído, e o prazo \
                 terminaria um dia útil depois.",
            format_date_br(fifth)
        ),
    );
}

impl Walk<'_> {
    /// The date the party is deemed notified, before the Art. 224 §1º boundary adjustment.
    pub(super) fn intimation_date(
        &mut self,
        request: &DeadlineRequest,
        calculation: &mut Calculation,
    ) -> Result<Date, DeadlineError> {
        let trigger = request.trigger_date;

        match request.trigger_kind {
            TriggerKind::Availability => self.availability_date(trigger, calculation),
            TriggerKind::Publication => self.publication_date(trigger, calculation),
            TriggerKind::Intimation => self.consulted_intimation_date(trigger),
            TriggerKind::TacitElectronic => self.tacit_electronic_date(trigger, calculation),
            TriggerKind::ElectronicCitationConfirmed => self.electronic_citation_confirmed_date(trigger, calculation),
            TriggerKind::BackwardFromEvent => Err(DeadlineError::InvalidBackwardDeadline),
            TriggerKind::Manual => self.manual_date(trigger, calculation),
        }
    }

    fn availability_date(&mut self, trigger: Date, calculation: &mut Calculation) -> Result<Date, DeadlineError> {
        self.step(
            trigger,
            StepKind::Trigger,
            "disponibilização no Diário da Justiça eletrônico".to_string(),
            None,
        );
        let publication = self.next_business_day_after(trigger)?;
        self.step(
            publication,
            StepKind::Publication,
            "data da publicação — primeiro dia útil seguinte ao da disponibilização".to_string(),
            Some("Art. 224 §2º CPC; Lei 11.419/2006, Art. 4º §3º"),
        );
        calculation.publication_date = Some(publication);
        Ok(publication)
    }

    fn publication_date(&mut self, trigger: Date, calculation: &mut Calculation) -> Result<Date, DeadlineError> {
        self.step(
            trigger,
            StepKind::Publication,
            "data da publicação".to_string(),
            Some("Art. 231, VII, CPC"),
        );
        if self.is_excluded(trigger) {
            push_warning(
                calculation,
                "publication_on_non_working_day",
                format!(
                    "A data de publicação informada ({}) não é dia útil; pela regra do Art. 224 §2º CPC \
                     a publicação é sempre um dia útil. Confira a data.",
                    format_date_br(trigger)
                ),
            );
        }
        calculation.publication_date = Some(trigger);
        Ok(trigger)
    }

    fn consulted_intimation_date(&mut self, trigger: Date) -> Result<Date, DeadlineError> {
        self.step(
            trigger,
            StepKind::Trigger,
            "intimação (consulta ao teor da intimação)".to_string(),
            Some("Lei 11.419/2006, Art. 5º §1º"),
        );
        if !self.is_excluded(trigger) {
            return Ok(trigger);
        }
        let moved = self.next_business_day_after(trigger)?;
        self.step(
            moved,
            StepKind::Postponed,
            "consulta em dia não útil — intimação considerada no primeiro dia útil seguinte".to_string(),
            Some("Lei 11.419/2006, Art. 5º §2º"),
        );
        Ok(moved)
    }

    fn tacit_electronic_date(&mut self, trigger: Date, calculation: &mut Calculation) -> Result<Date, DeadlineError> {
        self.step(
            trigger,
            StepKind::Trigger,
            "envio da intimação eletrônica".to_string(),
            Some("Lei 11.419/2006, Art. 5º §3º"),
        );
        // TODO(legal): whether a 10th day on a non-working day (or in the Art. 220 recess) shifts the tacit
        // intimation, and how the Domicílio Judicial Eletrônico rules (spike #7) change it. No shift = earlier date.
        let tacit = plus_days(trigger, TACIT_INTIMATION_DAYS)?;
        self.step(
            tacit,
            StepKind::Trigger,
            "intimação tácita — término dos 10 dias corridos sem consulta".to_string(),
            Some("Lei 11.419/2006, Art. 5º §3º"),
        );
        push_warning(
            calculation,
            "tacit_intimation_review",
            "Intimação tácita (Lei 11.419/2006, Art. 5º §3º): considerada realizada ao fim de 10 dias corridos \
             do envio, sem prorrogação. As regras do Domicílio Judicial Eletrônico estão em revisão jurídica."
                .to_string(),
        );
        Ok(tacit)
    }

    fn electronic_citation_confirmed_date(
        &mut self,
        trigger: Date,
        calculation: &mut Calculation,
    ) -> Result<Date, DeadlineError> {
        self.step(
            trigger,
            StepKind::Trigger,
            "confirmação do recebimento da citação eletrônica".to_string(),
            Some("Art. 231, IX, CPC; Res. CNJ 455/2022, Art. 20, §3º-B"),
        );
        let confirmed = self.citation_confirmation_day(trigger)?;
        let start = self.step_five_business_days(confirmed)?;
        let fifth = self.peek_next_business_day(start)?;
        warn_electronic_citation_reading(calculation, fifth);
        self.warn_if_fifth_day_suspended(calculation, fifth)?;
        Ok(start)
    }

    fn citation_confirmation_day(&mut self, trigger: Date) -> Result<Date, DeadlineError> {
        // A confirmation on a non-business day counts on the next business day (Res. CNJ 455/2022 Art. 20 §1º;
        // Lei 11.419/2006 Art. 5º §2º).
        let mut confirmed = trigger;
        if self.is_excluded(trigger) {
            confirmed = self.next_business_day_after(trigger)?;
            self.step(
                confirmed,
                StepKind::Postponed,
                "confirmação em dia não útil — considerada no primeiro dia útil seguinte".to_string(),
                Some("Res. CNJ 455/2022, Art. 20, §1º; Lei 11.419/2006, Art. 5º §2º"),
            );
        }
        Ok(confirmed)
    }

    fn step_five_business_days(&mut self, confirmed: Date) -> Result<Date, DeadlineError> {
        // TODO(legal): the 5 business days count every day the calendar does not exclude, including Art. 220
        // recess and court-suspension days (courts work then): the earlier reading.
        let mut start = confirmed;
        for n in 1..ELECTRONIC_CITATION_FIRST_COUNTED_DAY {
            start = self.next_business_day_after(start)?;
            self.step(
                start,
                StepKind::Trigger,
                format!("{n}º dia útil após a confirmação"),
                Some("Art. 231, IX, CPC"),
            );
        }
        Ok(start)
    }

    fn warn_if_fifth_day_suspended(&self, calculation: &mut Calculation, fifth: Date) -> Result<(), DeadlineError> {
        // #103, I5: recess and suspension days count among the 5, but if the 5th falls in one of them the
        // counting starts on the first business day after it.
        let suspended = |date: Date| {
            is_in_recess(date)
                || self
                    .reason(date)
                    .is_some_and(|r| r.kind == NonWorkingKind::DeadlineSuspension)
        };
        if suspended(fifth) {
            let mut first = fifth;
            for _ in 0..MAX_WALK_DAYS {
                if !suspended(first) && !self.is_excluded(first) {
                    break;
                }
                first = next_day(first)?;
            }
            push_warning(
                calculation,
                "electronic_citation_fifth_day_suspended",
                format!(
                    "O 5º dia útil após a confirmação ({}) cai no recesso forense ou numa suspensão de prazos: \
                     a contagem começa no primeiro dia útil seguinte, {}.",
                    format_date_br(fifth),
                    format_date_br(first)
                ),
            );
        }
        Ok(())
    }

    fn manual_date(&mut self, trigger: Date, calculation: &mut Calculation) -> Result<Date, DeadlineError> {
        self.step(
            trigger,
            StepKind::Trigger,
            "dia do começo informado manualmente".to_string(),
            Some("Art. 231 CPC"),
        );
        push_warning(
            calculation,
            "manual_trigger",
            "Data de início informada manualmente: confira se corresponde ao dia do começo do prazo (Art. 231 CPC)."
                .to_string(),
        );
        Ok(trigger)
    }

    /// Art. 224 §1º CPC: a start or end day with partial hours or unavailable systems moves to the next business day.
    /// The start day may land in the Art. 220 recess or a court suspension (courts work then); the end day must be countable.
    pub(super) fn postpone_boundary(&mut self, date: Date, boundary: Boundary) -> Result<Date, DeadlineError> {
        let Some(reason) = self.reason(date).filter(|r| r.kind.postpones_boundary()) else {
            return Ok(date);
        };

        let mut candidate = date;
        for _ in 0..MAX_WALK_DAYS {
            candidate = next_day(candidate)?;
            let acceptable = match (boundary, self.reason(candidate)) {
                (Boundary::Start, None) => true,
                (Boundary::Start, Some(r)) => !r.kind.excludes_day() && !r.kind.postpones_boundary(),
                (Boundary::End, None) => !is_in_recess(candidate),
                (Boundary::End, Some(_)) => false,
            };
            if acceptable {
                self.step(
                    candidate,
                    StepKind::Postponed,
                    format!(
                        "{} protraído: {} em {} — primeiro dia útil seguinte",
                        boundary.label(),
                        reason.description,
                        format_date_br(date)
                    ),
                    Some("Art. 224 §1º CPC"),
                );
                return Ok(candidate);
            }
        }

        Err(DeadlineError::DateOutOfRange)
    }

    /// Art. 219 CPC (business days only) and Art. 220 CPC (no counting 20/12–20/01). Returns the last counted day.
    pub(super) fn count_business_days(&mut self, start: Date, length: u32) -> Result<Date, DeadlineError> {
        let mut date = start;
        let mut counted = 0_u32;
        let mut in_recess_run = false;

        for _ in 0..MAX_WALK_DAYS {
            date = next_day(date)?;

            if is_in_recess(date) {
                self.step_recess_start(date, in_recess_run);
                in_recess_run = true;
                continue;
            }
            in_recess_run = false;

            if self.step_day(date, &mut counted) && counted == length {
                return Ok(date);
            }
        }

        Err(DeadlineError::DateOutOfRange)
    }

    /// Writes the trail step for one non-recess day; true when the day was counted.
    fn step_day(&mut self, date: Date, counted: &mut u32) -> bool {
        match self.reason(date) {
            Some(reason) if reason.kind.stops_counting() => {
                self.step(
                    date,
                    StepKind::Skipped,
                    format!("{} — não contado", reason.description),
                    Some(&reason.legal_basis),
                );
                false
            }
            reason => {
                *counted += 1;
                self.step_counted(date, *counted, reason);
                true
            }
        }
    }

    fn step_recess_start(&mut self, date: Date, in_recess_run: bool) {
        if !in_recess_run {
            self.step(
                date,
                StepKind::Suspended,
                "recesso forense — curso do prazo suspenso de 20/12 a 20/01, dias não contados".to_string(),
                Some("Art. 220 CPC"),
            );
        }
    }

    fn step_counted(&mut self, date: Date, counted: u32, reason: Option<NonWorkingReason>) {
        let note = reason
            .map(|r| format!(" ({}; conta no curso do prazo)", r.description))
            .unwrap_or_default();
        self.step(
            date,
            StepKind::Counted,
            format!("{counted}º dia útil{note}"),
            Some("Art. 219 CPC"),
        );
    }

    pub(super) fn next_business_day_after(&mut self, date: Date) -> Result<Date, DeadlineError> {
        let mut candidate = date;
        for _ in 0..MAX_WALK_DAYS {
            candidate = next_day(candidate)?;
            match self.reason(candidate) {
                Some(reason) if reason.kind.excludes_day() => self.step(
                    candidate,
                    StepKind::Skipped,
                    format!("{} — não é dia útil", reason.description),
                    Some(&reason.legal_basis),
                ),
                _ => return Ok(candidate),
            }
        }
        Err(DeadlineError::DateOutOfRange)
    }

    /// The next business day, without writing to the trail.
    pub(super) fn peek_next_business_day(&self, date: Date) -> Result<Date, DeadlineError> {
        let mut candidate = date;
        for _ in 0..MAX_WALK_DAYS {
            candidate = next_day(candidate)?;
            if !self.is_excluded(candidate) {
                return Ok(candidate);
            }
        }
        Err(DeadlineError::DateOutOfRange)
    }

    pub(super) fn is_excluded(&self, date: Date) -> bool {
        super::is_excluded(self.calendar, self.court, date)
    }

    pub(super) fn reason(&self, date: Date) -> Option<super::NonWorkingReason> {
        self.calendar.non_working_reason(self.court, date)
    }

    pub(super) fn step(&mut self, date: Date, kind: StepKind, description: String, legal_basis: Option<&str>) {
        self.trail.push(TrailStep {
            date,
            kind,
            description,
            legal_basis: legal_basis.map(ToString::to_string),
        });
    }
}
