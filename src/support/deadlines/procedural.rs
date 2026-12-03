use laravel::time::civil::Date;

use super::calendar::{CourtRef, NonWorkingDays, NonWorkingKind, is_in_recess};
use super::{
    Calculation, DeadlineError, DeadlineRequest, DoubledReason, LengthUnit, MAX_WALK_DAYS, RULE_VERSION, StepKind,
    TrailStep, TriggerKind, format_date_br, next_day, plus_days, push_warning, soft_target,
};

/// Lei 11.419/2006, Art. 5º §3º: "em até 10 (dez) dias corridos contados da data do envio da intimação".
const TACIT_INTIMATION_DAYS: u32 = 10;

/// CPC Art. 231 IX: "o quinto dia útil seguinte à confirmação […] do recebimento da citação realizada por meio
/// eletrônico". Read as the first counted day, so the excluded start day is the 4th business day (earlier reading).
const ELECTRONIC_CITATION_FIRST_COUNTED_DAY: u32 = 5;

/// Procedural deadline in business days (Arts. 219, 220, 224 and 231 CPC; Lei 11.419/2006, Arts. 4º and 5º).
pub fn calculate(request: &DeadlineRequest, calendar: &dyn NonWorkingDays) -> Result<Calculation, DeadlineError> {
    if request.unit != LengthUnit::BusinessDays {
        return Err(DeadlineError::ProceduralRequiresBusinessDays);
    }

    let mut walk = Walk {
        calendar,
        court: &request.court,
        trail: Vec::new(),
    };
    let mut calculation = Calculation {
        fatal_date: request.trigger_date,
        soft_date: request.trigger_date,
        start_date: request.trigger_date,
        publication_date: None,
        effective_length: request.length,
        trail: Vec::new(),
        warnings: Vec::new(),
        rule_version: RULE_VERSION.to_string(),
        calendar_entries: Vec::new(),
        channels: None,
    };

    // TODO(legal): Art. 231 V makes "o dia útil seguinte à consulta" the dia do começo, which Art. 224 then excludes.
    // We treat the notification date itself as the excluded start day (the earlier, conservative reading).
    let intimation_date = walk.intimation_date(request, &mut calculation)?;
    // #103, I5 (#81 round 2): for a confirmed electronic citation the 5th business day after the confirmation is the
    // first counted day, whatever the 4th day's hours (Res. CNJ 455/2022 Art. 20 §3º-B, "começa a correr no quinto dia
    // útil"); the 4th day is only the arithmetic step before it and is never protracted under Art. 224 §1º.
    let start_date = if request.trigger_kind == TriggerKind::ElectronicCitationConfirmed {
        intimation_date
    } else {
        walk.postpone_boundary(intimation_date, Boundary::Start)?
    };
    walk.step(
        start_date,
        StepKind::StartDay,
        "dia do começo do prazo — excluído da contagem".to_string(),
        Some("Art. 224, caput, CPC"),
    );

    let effective_length = doubled_length(request, &mut walk, &mut calculation)?;
    let last_counted = walk.count_business_days(start_date, effective_length)?;
    let fatal_date = walk.postpone_boundary(last_counted, Boundary::End)?;

    // #103, I8 (#81 round 2): reduced hours on the end day protract it (Art. 224 §1º), but in electronic records the
    // court's system may already accept filings that day, so the original date is recommended.
    if fatal_date != last_counted
        && walk
            .reason(last_counted)
            .is_some_and(|r| r.kind == NonWorkingKind::PartialHours)
    {
        push_warning(
            &mut calculation,
            "end_postponed_partial_hours",
            format!(
                "Vencimento adiado por expediente reduzido (art. 224, § 1º, CPC). Em autos eletrônicos, recomenda-se \
                 protocolar até a data original ({}) por segurança.",
                format_date_br(last_counted)
            ),
        );
    }

    // #98, item 7: Art. 224 §1º protracts a start day with "indisponibilidade da comunicação eletrônica". The
    // postponement stays, and the fatal date without it is shown as the earlier, cautious alternative.
    let outage_on_start = start_date != intimation_date
        && walk
            .reason(intimation_date)
            .is_some_and(|r| r.kind == NonWorkingKind::SystemUnavailable);
    if outage_on_start {
        let mut alternative = Walk {
            calendar,
            court: &request.court,
            trail: Vec::new(),
        };
        let alternative_last = alternative.count_business_days(intimation_date, effective_length)?;
        let alternative_fatal = alternative.postpone_boundary(alternative_last, Boundary::End)?;
        if alternative_fatal < fatal_date {
            push_warning(
                &mut calculation,
                "start_postponed_by_outage",
                format!(
                    "O dia do começo ({}) teve indisponibilidade do sistema e foi protraído para {} (Art. 224, §1º, \
                     CPC), o que leva o vencimento a {}. Sem essa protração, o vencimento seria {}: por cautela, \
                     considere {}.",
                    format_date_br(intimation_date),
                    format_date_br(start_date),
                    format_date_br(fatal_date),
                    format_date_br(alternative_fatal),
                    format_date_br(alternative_fatal)
                ),
            );
        }
    }
    walk.step(
        fatal_date,
        StepKind::Fatal,
        "prazo fatal (vencimento)".to_string(),
        Some("Art. 224, caput, CPC"),
    );

    let (soft_date, clamped) = soft_target(
        fatal_date,
        request.soft_offset_days,
        start_date,
        &request.court,
        calendar,
    )?;
    walk.step(
        soft_date,
        StepKind::SoftTarget,
        format!(
            "prazo interno — {} dia(s) útil(eis) antes do vencimento",
            request.soft_offset_days
        ),
        None,
    );
    if clamped {
        push_warning(
            &mut calculation,
            "soft_deadline_clamped",
            "O prazo interno foi ajustado para não ficar antes do início do prazo.".to_string(),
        );
    }

    calculation.fatal_date = fatal_date;
    calculation.soft_date = soft_date;
    calculation.start_date = start_date;
    calculation.effective_length = effective_length;
    calculation.trail = walk.trail;

    Ok(calculation)
}

fn doubled_length(
    request: &DeadlineRequest,
    walk: &mut Walk<'_>,
    calculation: &mut Calculation,
) -> Result<u32, DeadlineError> {
    let Some(reason) = request.doubled_reason else {
        return Ok(request.length);
    };

    let doubled = request.length.checked_mul(2).ok_or(DeadlineError::InvalidLength)?;
    walk.step(
        request.trigger_date,
        StepKind::Doubled,
        format!(
            "prazo em dobro ({}) — {} dias úteis passam a {}",
            reason.label_pt(),
            request.length,
            doubled
        ),
        Some(reason.legal_basis()),
    );

    // The exceptions below are warnings, never inferred: the engine cannot know the court, the procedure or whether a
    // statute sets a prazo próprio (docs/domain/deadlines.md §2a, item 4).
    let message = match reason {
        DoubledReason::CoPartiesDistinctCounsel => {
            "Art. 229 CPC: a contagem em dobro não se aplica a processos em autos eletrônicos (§2º, vedação legal \
             expressa) e cessa se, havendo apenas 2 réus, a defesa for oferecida por apenas um deles (§1º). Também \
             não se aplica nos Juizados Especiais da Lei 9.099/1995 (vedação jurisprudencial, pela celeridade do \
             rito; não há artigo de lei). Confirme antes de usar."
        }
        DoubledReason::PublicProsecutor => {
            "Art. 180 §2º CPC: não há contagem em dobro quando a lei estabelecer prazo próprio para o Ministério Público. \
             O prazo conta da intimação pessoal."
        }
        DoubledReason::PublicTreasury => {
            "Art. 183 §2º CPC: não há contagem em dobro quando a lei estabelecer, de forma expressa, prazo próprio para o \
             ente público, como a impugnação ao cumprimento de sentença (Art. 535 CPC, 30 dias), os embargos à execução \
             (Art. 910 CPC, 30 dias) e as informações da autoridade coatora no mandado de segurança (Lei 12.016/2009, \
             Art. 7º, I, 10 dias). Nos Juizados Especiais Federais e da Fazenda Pública há vedação legal expressa \
             (Leis 10.259/2001 art. 9º e 12.153/2009 art. 7º: \"Não haverá prazo diferenciado\"). No controle \
             concentrado de constitucionalidade há vedação jurisprudencial (STF; não há artigo de lei). O prazo conta \
             da intimação pessoal."
        }
        DoubledReason::PublicDefender => {
            "Art. 186 §4º CPC: não há contagem em dobro quando a lei estabelecer prazo próprio para a Defensoria Pública. \
             O prazo conta da intimação pessoal."
        }
    };
    push_warning(calculation, "doubled_deadline_conditions", message.to_string());
    push_warning(
        calculation,
        "doubling_does_not_stack",
        "As hipóteses de prazo em dobro (Arts. 180, 183, 186 e 229 CPC) não se acumulam: mesmo que mais de uma se \
         aplique, o prazo é dobrado uma única vez. Prazos materiais (decadência, prescrição) nunca são dobrados."
            .to_string(),
    );

    Ok(doubled)
}

#[derive(Clone, Copy)]
enum Boundary {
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

struct Walk<'a> {
    calendar: &'a dyn NonWorkingDays,
    court: &'a CourtRef,
    trail: Vec<TrailStep>,
}

impl Walk<'_> {
    /// The date the party is deemed notified, before the Art. 224 §1º boundary adjustment.
    fn intimation_date(
        &mut self,
        request: &DeadlineRequest,
        calculation: &mut Calculation,
    ) -> Result<Date, DeadlineError> {
        let trigger = request.trigger_date;

        match request.trigger_kind {
            TriggerKind::Availability => {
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
            TriggerKind::Publication => {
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
            TriggerKind::Intimation => {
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
            TriggerKind::TacitElectronic => {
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
            TriggerKind::ElectronicCitationConfirmed => {
                self.step(
                    trigger,
                    StepKind::Trigger,
                    "confirmação do recebimento da citação eletrônica".to_string(),
                    Some("Art. 231, IX, CPC; Res. CNJ 455/2022, Art. 20, §3º-B"),
                );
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
                let fifth = self.peek_next_business_day(start)?;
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
                Ok(start)
            }
            TriggerKind::BackwardFromEvent => Err(DeadlineError::InvalidBackwardDeadline),
            TriggerKind::Manual => {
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
        }
    }

    /// Art. 224 §1º CPC: a start or end day with partial hours or unavailable systems moves to the next business day.
    /// The start day may land in the Art. 220 recess or a court suspension (courts work then); the end day must be countable.
    fn postpone_boundary(&mut self, date: Date, boundary: Boundary) -> Result<Date, DeadlineError> {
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
    fn count_business_days(&mut self, start: Date, length: u32) -> Result<Date, DeadlineError> {
        let mut date = start;
        let mut counted = 0;
        let mut in_recess_run = false;

        for _ in 0..MAX_WALK_DAYS {
            date = next_day(date)?;

            if is_in_recess(date) {
                if !in_recess_run {
                    self.step(
                        date,
                        StepKind::Suspended,
                        "recesso forense — curso do prazo suspenso de 20/12 a 20/01, dias não contados".to_string(),
                        Some("Art. 220 CPC"),
                    );
                }
                in_recess_run = true;
                continue;
            }
            in_recess_run = false;

            match self.reason(date) {
                Some(reason) if reason.kind.stops_counting() => {
                    self.step(
                        date,
                        StepKind::Skipped,
                        format!("{} — não contado", reason.description),
                        Some(&reason.legal_basis),
                    );
                }
                reason => {
                    counted += 1;
                    let note = reason
                        .map(|r| format!(" ({}; conta no curso do prazo)", r.description))
                        .unwrap_or_default();
                    self.step(
                        date,
                        StepKind::Counted,
                        format!("{counted}º dia útil{note}"),
                        Some("Art. 219 CPC"),
                    );
                    if counted == length {
                        return Ok(date);
                    }
                }
            }
        }

        Err(DeadlineError::DateOutOfRange)
    }

    fn next_business_day_after(&mut self, date: Date) -> Result<Date, DeadlineError> {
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
    fn peek_next_business_day(&self, date: Date) -> Result<Date, DeadlineError> {
        let mut candidate = date;
        for _ in 0..MAX_WALK_DAYS {
            candidate = next_day(candidate)?;
            if !self.is_excluded(candidate) {
                return Ok(candidate);
            }
        }
        Err(DeadlineError::DateOutOfRange)
    }

    fn is_excluded(&self, date: Date) -> bool {
        super::is_excluded(self.calendar, self.court, date)
    }

    fn reason(&self, date: Date) -> Option<super::NonWorkingReason> {
        self.calendar.non_working_reason(self.court, date)
    }

    fn step(&mut self, date: Date, kind: StepKind, description: String, legal_basis: Option<&str>) {
        self.trail.push(TrailStep {
            date,
            kind,
            description,
            legal_basis: legal_basis.map(ToString::to_string),
        });
    }
}
