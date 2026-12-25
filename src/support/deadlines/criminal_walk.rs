//! Day by day through a criminal deadline (#519): the notice, the first counted day, every calendar day and the last
//! one. Rules and warnings: [`super::criminal`].

use laravel::time::civil::Date;

use super::calendar::{NonWorkingDays, NonWorkingKind, NonWorkingReason, is_in_recess, is_weekend};
use super::{
    DeadlineError, DeadlineRequest, MAX_WALK_DAYS, StepKind, TrailStep, TriggerKind, format_date_br, next_day,
    plus_days,
};

/// Lei 11.419/2006, Art. 5º §3º: "em até 10 (dez) dias corridos contados da data do envio da intimação".
const TACIT_INTIMATION_DAYS: u32 = 10;
const DEFENDER_BASIS: &str = "LC 80/1994, Arts. 44, I, 89, I, e 128, I";

/// One count, with or without the suspension of art. 798-A.
pub(super) struct Count<'a> {
    request: &'a DeadlineRequest,
    calendar: &'a dyn NonWorkingDays,
    suspends: bool,
    pub(super) trail: Vec<TrailStep>,
    pub(super) warnings: Vec<(&'static str, String)>,
    pub(super) publication: Option<Date>,
    pub(super) start: Date,
    pub(super) length: u32,
    pub(super) fatal: Date,
}

impl<'a> Count<'a> {
    pub(super) fn run(
        request: &'a DeadlineRequest,
        calendar: &'a dyn NonWorkingDays,
        suspends: bool,
    ) -> Result<Self, DeadlineError> {
        let mut count = Self {
            request,
            calendar,
            suspends,
            trail: Vec::new(),
            warnings: Vec::new(),
            publication: None,
            start: request.trigger_date,
            length: request.length,
            fatal: request.trigger_date,
        };
        count.start = count.notice()?;
        count.step(
            count.start,
            StepKind::StartDay,
            "dia do começo do prazo — excluído da contagem".to_string(),
            Some("Art. 798, §§ 1º e 5º, CPP"),
        );
        count.double()?;
        let last = count.count_days()?;
        count.fatal = count.end_day(last)?;
        count.step(
            count.fatal,
            StepKind::Fatal,
            "prazo fatal (vencimento)".to_string(),
            Some("Art. 798, § 1º, CPP"),
        );
        Ok(count)
    }

    /// The day the party is deemed notified: the day that is left out.
    fn notice(&mut self) -> Result<Date, DeadlineError> {
        let trigger = self.request.trigger_date;
        match self.request.trigger_kind {
            TriggerKind::Availability => self.published_after(trigger),
            TriggerKind::Publication => Ok(self.published_on(trigger)),
            TriggerKind::Intimation => self.consulted(trigger),
            TriggerKind::TacitElectronic => self.tacit(trigger),
            TriggerKind::Manual => {
                self.step(
                    trigger,
                    StepKind::Trigger,
                    "dia da intimação, da audiência ou da ciência, informado manualmente".to_string(),
                    Some("Art. 798, § 5º, CPP; Súmula 710 STF"),
                );
                Ok(trigger)
            }
            TriggerKind::BackwardFromEvent => Err(DeadlineError::InvalidBackwardDeadline),
            TriggerKind::ElectronicCitationConfirmed => Err(DeadlineError::CriminalElectronicCitation),
        }
    }

    fn published_after(&mut self, available: Date) -> Result<Date, DeadlineError> {
        self.step(
            available,
            StepKind::Trigger,
            "disponibilização no Diário da Justiça eletrônico".to_string(),
            None,
        );
        let publication = self.next_working_day(available)?;
        self.step(
            publication,
            StepKind::Publication,
            "data da publicação — primeiro dia útil seguinte ao da disponibilização".to_string(),
            Some("Lei 11.419/2006, Art. 4º, § 3º"),
        );
        self.publication = Some(publication);
        Ok(publication)
    }

    fn published_on(&mut self, publication: Date) -> Date {
        self.step(
            publication,
            StepKind::Publication,
            "data da publicação".to_string(),
            Some("Lei 11.419/2006, Art. 4º, § 3º"),
        );
        if self.closed(publication).is_some() {
            self.warn(
                "publication_on_non_working_day",
                format!(
                    "A data de publicação informada ({}) não é dia útil; pela Lei 11.419/2006, Art. 4º, § 3º, a \
                     publicação é sempre um dia útil. Confira a data.",
                    format_date_br(publication)
                ),
            );
        }
        self.publication = Some(publication);
        publication
    }

    fn consulted(&mut self, trigger: Date) -> Result<Date, DeadlineError> {
        self.step(
            trigger,
            StepKind::Trigger,
            "intimação (consulta ao teor da intimação)".to_string(),
            Some("Lei 11.419/2006, Art. 5º §1º"),
        );
        if self.closed(trigger).is_none() {
            return Ok(trigger);
        }
        let moved = self.next_working_day(trigger)?;
        self.step(
            moved,
            StepKind::Postponed,
            "consulta em dia não útil — intimação considerada no primeiro dia útil seguinte".to_string(),
            Some("Lei 11.419/2006, Art. 5º §2º"),
        );
        Ok(moved)
    }

    fn tacit(&mut self, trigger: Date) -> Result<Date, DeadlineError> {
        self.step(
            trigger,
            StepKind::Trigger,
            "envio da intimação eletrônica".to_string(),
            Some("Lei 11.419/2006, Art. 5º §3º"),
        );
        let tacit = plus_days(trigger, TACIT_INTIMATION_DAYS)?;
        self.step(
            tacit,
            StepKind::Trigger,
            "intimação tácita — término dos 10 dias corridos sem consulta".to_string(),
            Some("Lei 11.419/2006, Art. 5º §3º"),
        );
        self.warn(
            "tacit_intimation_review",
            "Intimação tácita (Lei 11.419/2006, Art. 5º §3º): considerada realizada ao fim de 10 dias corridos do \
             envio, sem prorrogação."
                .to_string(),
        );
        Ok(tacit)
    }

    fn double(&mut self) -> Result<(), DeadlineError> {
        if self.request.doubled_reason.is_none() {
            return Ok(());
        }
        self.length = self.request.length.checked_mul(2).ok_or(DeadlineError::InvalidLength)?;
        self.step(
            self.request.trigger_date,
            StepKind::Doubled,
            format!(
                "prazo em dobro (Defensoria Pública) — {} dias passam a {}",
                self.request.length, self.length
            ),
            Some(DEFENDER_BASIS),
        );
        Ok(())
    }

    /// The first counted day is the first working day after the notice; from there every calendar day counts, except
    /// the days of a suspension that applies. Returns the last counted day.
    fn count_days(&mut self) -> Result<Date, DeadlineError> {
        let mut date = self.start;
        let mut counted = 0;
        let mut suspended_run = false;
        for _ in 0..MAX_WALK_DAYS {
            date = next_day(date)?;
            if self.suspends && is_in_recess(date) {
                self.step_suspended(date, suspended_run);
                suspended_run = true;
                continue;
            }
            suspended_run = false;
            if counted == 0 && self.skipped_before_start(date) {
                continue;
            }
            counted += 1;
            self.step_counted(date, counted);
            if counted == self.length {
                return Ok(date);
            }
        }
        Err(DeadlineError::DateOutOfRange)
    }

    fn step_suspended(&mut self, date: Date, already_said: bool) {
        if !already_said {
            self.step(
                date,
                StepKind::Suspended,
                "curso do prazo suspenso de 20/12 a 20/01 — dias não contados".to_string(),
                Some("Art. 798-A, caput, CPP"),
            );
        }
    }

    fn skipped_before_start(&mut self, date: Date) -> bool {
        let Some(reason) = self.closed(date) else {
            return false;
        };
        self.step(
            date,
            StepKind::Skipped,
            format!(
                "{} — a contagem começa no primeiro dia útil seguinte",
                reason.description
            ),
            Some("Lei 11.419/2006, Art. 4º, § 4º; Súmula 310 STF"),
        );
        true
    }

    fn step_counted(&mut self, date: Date, counted: u32) {
        let reason = self.reason(date);
        if let Some(reason) = reason.as_ref().filter(|r| r.kind == NonWorkingKind::DeadlineSuspension)
            && !is_in_recess(date)
        {
            self.warn_once("criminal_court_suspension", court_suspension_message(date, reason));
        }
        let mut description = format!("{counted}º dia corrido");
        if let Some(reason) = reason {
            description.push_str(&format!(" ({}; conta no prazo)", reason.description));
        }
        let mut basis = "Art. 798, caput, CPP";
        if is_in_recess(date)
            && let Some(rule) = self.request.recess
        {
            basis = rule.legal_basis();
            description.push_str(&format!(" — sem suspensão: {}", rule.label_pt()));
        }
        self.step(date, StepKind::Counted, description, Some(basis));
    }

    /// Art. 798 §3º; Lei 1.408/1951 art. 3º for a Saturday; Lei 11.419/2006 art. 10 §2º for an unavailable system.
    fn end_day(&mut self, last: Date) -> Result<Date, DeadlineError> {
        let outage = |reason: &NonWorkingReason| reason.kind == NonWorkingKind::SystemUnavailable;
        let Some(reason) = self.holds_the_end(last).or_else(|| self.reason(last).filter(outage)) else {
            self.warn_end_kept(last);
            return Ok(last);
        };
        let mut end = last;
        for _ in 0..MAX_WALK_DAYS {
            end = next_day(end)?;
            if self.holds_the_end(end).is_none() && !self.reason(end).is_some_and(|r| outage(&r)) {
                self.step_moved(last, end, &reason);
                self.warn_moved_into_recess(last, end);
                return Ok(end);
            }
        }
        Err(DeadlineError::DateOutOfRange)
    }

    fn step_moved(&mut self, last: Date, end: Date, reason: &NonWorkingReason) {
        let basis = match reason.kind {
            NonWorkingKind::SystemUnavailable => "Lei 11.419/2006, Art. 10, § 2º",
            _ => "Art. 798, § 3º, CPP; Lei 1.408/1951, Art. 3º",
        };
        self.step(
            end,
            StepKind::Postponed,
            format!(
                "vencimento prorrogado: {} em {} — primeiro dia útil seguinte",
                reason.description,
                format_date_br(last)
            ),
            Some(basis),
        );
    }

    /// The count ended before 20/12 and the next working day falls in the suspension.
    /// TODO(legal): whether the last day then waits for the end of the suspension. The earlier day is adopted.
    fn warn_moved_into_recess(&mut self, last: Date, end: Date) {
        if self.suspends && !is_in_recess(last) && is_in_recess(end) {
            self.warn(
                "criminal_end_meets_suspension",
                format!(
                    "O último dia ({}) não teve expediente e o dia útil seguinte ({}) já está na suspensão de 20/12 a \
                     20/01 (Art. 798-A CPP). A lei não diz se o vencimento passa para depois de 20/01: por cautela, \
                     vale a data mais cedo.",
                    format_date_br(last),
                    format_date_br(end)
                ),
            );
        }
    }

    /// The last day stays although the court did not work, or not the whole day: the reading that gives the earlier
    /// date. TODO(legal): CPC art. 224 §1º in criminal procedure (CPP art. 3º), and court closures in the recess when
    /// the time runs.
    fn warn_end_kept(&mut self, last: Date) {
        let Some(reason) = self.reason(last) else { return };
        let closed_in_recess = reason.kind.excludes_day();
        if closed_in_recess || reason.kind == NonWorkingKind::PartialHours {
            self.warn(
                "criminal_end_not_moved",
                format!(
                    "O vencimento ({}) cai em {}. A data foi mantida por cautela, porque não é certo que a lei a \
                     prorrogue neste caso: protocole até ela ou confirme com o juízo.",
                    format_date_br(last),
                    reason.description
                ),
            );
        }
    }

    fn next_working_day(&mut self, date: Date) -> Result<Date, DeadlineError> {
        let mut candidate = date;
        for _ in 0..MAX_WALK_DAYS {
            candidate = next_day(candidate)?;
            let Some(reason) = self.closed(candidate) else {
                return Ok(candidate);
            };
            self.step(
                candidate,
                StepKind::Skipped,
                format!("{} — não é dia útil", reason.description),
                Some(&reason.legal_basis),
            );
        }
        Err(DeadlineError::DateOutOfRange)
    }

    fn reason(&self, date: Date) -> Option<NonWorkingReason> {
        self.calendar.non_working_reason(&self.request.court, date)
    }

    /// Why nothing can be filed or published that day, or `None`. While the time runs between 20/12 and 20/01, a
    /// court's recess is not a reason: the law keeps these deadlines going then. Weekends and holidays still are.
    fn closed(&self, date: Date) -> Option<NonWorkingReason> {
        if self.suspends {
            return self.reason(date).filter(|r| r.kind.excludes_day());
        }
        self.holds_the_end(date)
    }

    /// Why the last day moves on. The recess of a court never does it, also when the time is suspended: a last day just
    /// before 20/12 would jump over the whole recess, and the law does not say so. Weekends and holidays move it.
    fn holds_the_end(&self, date: Date) -> Option<NonWorkingReason> {
        let reason = self.reason(date).filter(|r| r.kind.excludes_day())?;
        let civil = reason.kind.is_civil_non_working() || is_weekend(date);
        (!is_in_recess(date) || civil).then_some(reason)
    }

    fn step(&mut self, date: Date, kind: StepKind, description: String, legal_basis: Option<&str>) {
        self.trail.push(TrailStep {
            date,
            kind,
            description,
            legal_basis: legal_basis.map(ToString::to_string),
        });
    }

    fn warn(&mut self, code: &'static str, message: String) {
        self.warnings.push((code, message));
    }

    fn warn_once(&mut self, code: &'static str, message: String) {
        if !self.warnings.iter().any(|(known, _)| *known == code) {
            self.warn(code, message);
        }
    }
}

/// TODO(legal): whether a court act that suspends deadlines reaches criminal ones. The days count: earlier date.
fn court_suspension_message(date: Date, reason: &NonWorkingReason) -> String {
    format!(
        "O tribunal suspendeu prazos em {} ({}). Os dias foram contados por cautela: confirme no ato se ele alcança \
         prazos penais. Se alcançar, o vencimento é posterior.",
        format_date_br(date),
        reason.description
    )
}
