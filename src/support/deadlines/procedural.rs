use laravel::time::civil::Date;

use super::calendar::{NonWorkingDays, NonWorkingKind};
use super::procedural_walk::{Boundary, Walk};
use super::{
    Calculation, DeadlineError, DeadlineRequest, DoubledReason, LengthUnit, RULE_VERSION, StepKind, TriggerKind,
    format_date_br, push_warning, soft_target,
};

/// Procedural deadline in business days (Arts. 219, 220, 224 and 231 CPC; Lei 11.419/2006, Arts. 4º and 5º).
pub fn calculate(request: &DeadlineRequest, calendar: &dyn NonWorkingDays) -> Result<Calculation, DeadlineError> {
    if request.unit != LengthUnit::BusinessDays {
        return Err(DeadlineError::ProceduralRequiresBusinessDays);
    }

    let mut walk = new_walk(request, calendar);
    let mut calculation = blank_calculation(request);
    // TODO(legal): Art. 231 V makes "o dia útil seguinte à consulta" the dia do começo, which Art. 224 then excludes.
    // We treat the notification date itself as the excluded start day (the earlier, conservative reading).
    let intimation_date = walk.intimation_date(request, &mut calculation)?;
    let start_date = start_day(request, &mut walk, intimation_date)?;

    let effective_length = doubled_length(request, &mut walk, &mut calculation)?;
    let last_counted = walk.count_business_days(start_date, effective_length)?;
    let fatal_date = walk.postpone_boundary(last_counted, Boundary::End)?;
    warn_end_postponed_partial_hours(&walk, &mut calculation, fatal_date, last_counted);
    let dates = OutageDates {
        intimation: intimation_date,
        start: start_date,
        fatal: fatal_date,
    };
    warn_start_postponed_by_outage(request, calendar, &walk, &mut calculation, effective_length, dates)?;
    walk.step(
        fatal_date,
        StepKind::Fatal,
        "prazo fatal (vencimento)".to_string(),
        Some("Art. 224, caput, CPC"),
    );

    let soft_date = push_soft_target(request, calendar, &mut walk, &mut calculation, fatal_date, start_date)?;

    calculation.fatal_date = fatal_date;
    calculation.soft_date = soft_date;
    calculation.start_date = start_date;
    calculation.effective_length = effective_length;
    calculation.trail = walk.trail;

    Ok(calculation)
}

fn blank_calculation(request: &DeadlineRequest) -> Calculation {
    Calculation {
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
    }
}

fn start_day(request: &DeadlineRequest, walk: &mut Walk<'_>, intimation_date: Date) -> Result<Date, DeadlineError> {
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
    Ok(start_date)
}

fn warn_end_postponed_partial_hours(
    walk: &Walk<'_>,
    calculation: &mut Calculation,
    fatal_date: Date,
    last_counted: Date,
) {
    // #103, I8 (#81 round 2): reduced hours on the end day protract it (Art. 224 §1º), but in electronic records the
    // court's system may already accept filings that day, so the original date is recommended.
    if fatal_date != last_counted
        && walk
            .reason(last_counted)
            .is_some_and(|r| r.kind == NonWorkingKind::PartialHours)
    {
        push_warning(
            calculation,
            "end_postponed_partial_hours",
            format!(
                "Vencimento adiado por expediente reduzido (art. 224, § 1º, CPC). Em autos eletrônicos, recomenda-se \
                 protocolar até a data original ({}) por segurança.",
                format_date_br(last_counted)
            ),
        );
    }
}

struct OutageDates {
    intimation: Date,
    start: Date,
    fatal: Date,
}

fn warn_start_postponed_by_outage(
    request: &DeadlineRequest,
    calendar: &dyn NonWorkingDays,
    walk: &Walk<'_>,
    calculation: &mut Calculation,
    effective_length: u32,
    dates: OutageDates,
) -> Result<(), DeadlineError> {
    let OutageDates {
        intimation: intimation_date,
        start: start_date,
        fatal: fatal_date,
    } = dates;
    // #98, item 7: Art. 224 §1º protracts a start day with "indisponibilidade da comunicação eletrônica". The
    // postponement stays, and the fatal date without it is shown as the earlier, cautious alternative.
    let outage_on_start = start_date != intimation_date
        && walk
            .reason(intimation_date)
            .is_some_and(|r| r.kind == NonWorkingKind::SystemUnavailable);
    if outage_on_start {
        let alternative_fatal = outage_alternative_fatal(request, calendar, intimation_date, effective_length)?;
        if alternative_fatal < fatal_date {
            push_warning(
                calculation,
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
    Ok(())
}

fn new_walk<'a>(request: &'a DeadlineRequest, calendar: &'a dyn NonWorkingDays) -> Walk<'a> {
    Walk {
        calendar,
        court: &request.court,
        trail: Vec::new(),
    }
}

fn outage_alternative_fatal(
    request: &DeadlineRequest,
    calendar: &dyn NonWorkingDays,
    intimation_date: Date,
    effective_length: u32,
) -> Result<Date, DeadlineError> {
    let mut alternative = Walk {
        calendar,
        court: &request.court,
        trail: Vec::new(),
    };
    let alternative_last = alternative.count_business_days(intimation_date, effective_length)?;
    let alternative_fatal = alternative.postpone_boundary(alternative_last, Boundary::End)?;
    Ok(alternative_fatal)
}

fn push_soft_target(
    request: &DeadlineRequest,
    calendar: &dyn NonWorkingDays,
    walk: &mut Walk<'_>,
    calculation: &mut Calculation,
    fatal_date: Date,
    start_date: Date,
) -> Result<Date, DeadlineError> {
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
            calculation,
            "soft_deadline_clamped",
            "O prazo interno foi ajustado para não ficar antes do início do prazo.".to_string(),
        );
    }
    Ok(soft_date)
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
    let message = doubled_conditions_message(reason);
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

fn doubled_conditions_message(reason: DoubledReason) -> &'static str {
    match reason {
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
    }
}
