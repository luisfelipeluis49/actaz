use laravel::time::civil::Date;

use super::calendar::{NonWorkingDays, NonWorkingReason, is_in_recess, is_weekend};
use super::{
    Calculation, DeadlineError, DeadlineRequest, LengthUnit, MAX_WALK_DAYS, RULE_VERSION, StepKind, SubstantiveNature,
    TrailStep, format_date_br, next_day, plus_days, push_warning, soft_target,
};

/// Substantive deadline (prazo material, prescricional or decadencial) under Código Civil Art. 132.
pub fn calculate(request: &DeadlineRequest, calendar: &dyn NonWorkingDays) -> Result<Calculation, DeadlineError> {
    if request.unit == LengthUnit::BusinessDays {
        return Err(DeadlineError::SubstantiveRequiresCalendarUnit);
    }
    if request.doubled_reason.is_some() {
        return Err(DeadlineError::DoublingRequiresProcedural);
    }

    let start = request.trigger_date;
    let mut trail = vec![step(
        start,
        StepKind::StartDay,
        "dia do começo — excluído da contagem".to_string(),
        "Código Civil, Art. 132, caput",
    )];
    let mut calculation = blank_calculation(request);
    let nominal_end = nominal_end(request, start, &mut trail)?;
    let fatal_date = extend_past_holiday(request, calendar, nominal_end, &mut trail, &mut calculation)?;
    trail.push(fatal_step(request, fatal_date));

    recess_warning(
        fatal_date,
        fatal_date != nominal_end,
        request.substantive_nature.unwrap_or_default(),
        &mut calculation,
    );

    let soft_date = push_soft_target(request, calendar, fatal_date, start, &mut trail, &mut calculation)?;

    calculation.fatal_date = fatal_date;
    calculation.soft_date = soft_date;
    calculation.trail = trail;
    Ok(calculation)
}

fn fatal_step(request: &DeadlineRequest, fatal_date: Date) -> TrailStep {
    step(
        fatal_date,
        StepKind::Fatal,
        format!(
            "prazo fatal (vencimento) — prazo material {}",
            request.substantive_nature.unwrap_or_default().label_pt()
        ),
        "Código Civil, Art. 132",
    )
}

fn blank_calculation(request: &DeadlineRequest) -> Calculation {
    let start = request.trigger_date;
    Calculation {
        fatal_date: start,
        soft_date: start,
        start_date: start,
        publication_date: None,
        effective_length: request.length,
        trail: Vec::new(),
        warnings: Vec::new(),
        rule_version: RULE_VERSION.to_string(),
        calendar_entries: Vec::new(),
        channels: None,
    }
}

fn nominal_end(request: &DeadlineRequest, start: Date, trail: &mut Vec<TrailStep>) -> Result<Date, DeadlineError> {
    Ok(match request.unit {
        LengthUnit::Days => {
            let end = plus_days(start, request.length)?;
            trail.push(step(
                end,
                StepKind::Counted,
                format!("{} dia(s) corrido(s) — dia do vencimento incluído", request.length),
                "Código Civil, Art. 132, caput",
            ));
            end
        }
        LengthUnit::Months | LengthUnit::Years => {
            let months = if request.unit == LengthUnit::Years {
                request.length.checked_mul(12).ok_or(DeadlineError::InvalidLength)?
            } else {
                request.length
            };
            let (end, exact) = add_months(start, months)?;
            let unit = if request.unit == LengthUnit::Years {
                "ano(s)"
            } else {
                "mês(es)"
            };
            let description = if exact {
                format!("{} {unit} — vence no dia de igual número ao do início", request.length)
            } else {
                format!(
                    "{} {unit} — sem dia de igual número no mês do vencimento, vence no dia imediato",
                    request.length
                )
            };
            trail.push(step(end, StepKind::Counted, description, "Código Civil, Art. 132, §3º"));
            end
        }
        LengthUnit::BusinessDays => unreachable!("rejected above"),
    })
}

fn push_soft_target(
    request: &DeadlineRequest,
    calendar: &dyn NonWorkingDays,
    fatal_date: Date,
    start: Date,
    trail: &mut Vec<TrailStep>,
    calculation: &mut Calculation,
) -> Result<Date, DeadlineError> {
    let (soft_date, clamped) = soft_target(fatal_date, request.soft_offset_days, start, &request.court, calendar)?;
    trail.push(TrailStep {
        date: soft_date,
        kind: StepKind::SoftTarget,
        description: format!(
            "prazo interno — {} dia(s) útil(eis) antes do vencimento",
            request.soft_offset_days
        ),
        legal_basis: None,
    });
    if clamped {
        push_warning(
            calculation,
            "soft_deadline_clamped",
            "O prazo interno foi ajustado para não ficar antes do início do prazo.".to_string(),
        );
    }
    Ok(soft_date)
}

/// Código Civil, Art. 132 §3º: "Os prazos de meses e anos expiram no dia de igual número do de início,
/// ou no imediato, se faltar exata correspondência." Returns the end date and whether the day number existed.
pub fn add_months(start: Date, months: u32) -> Result<(Date, bool), DeadlineError> {
    let total = i64::from(start.year()) * 12 + i64::from(start.month() - 1) + i64::from(months);
    let year = i16::try_from(total.div_euclid(12)).map_err(|_| DeadlineError::DateOutOfRange)?;
    let month = (total.rem_euclid(12) + 1) as i8;

    let first_of_month = Date::new(year, month, 1).map_err(|_| DeadlineError::DateOutOfRange)?;
    if start.day() <= first_of_month.days_in_month() {
        let end = Date::new(year, month, start.day()).map_err(|_| DeadlineError::DateOutOfRange)?;
        return Ok((end, true));
    }

    let last_of_month = first_of_month.last_of_month();
    Ok((next_day(last_of_month)?, false))
}

/// Código Civil, Art. 132 §1º: "Se o dia do vencimento cair em feriado, considerar-se-á prorrogado o prazo até o seguinte dia útil."
///
/// - Judicial (filing a case): extended past any day without court business, as Art. 975 §1º CPC says for the ação
///   rescisória ("férias forenses, recesso, feriados ou em dia em que não houver expediente forense").
/// - Extrajudicial: extended only past weekends and civil holidays; a court-only day never extends it (#98, item 2).
fn extend_past_holiday(
    request: &DeadlineRequest,
    calendar: &dyn NonWorkingDays,
    nominal_end: Date,
    trail: &mut Vec<TrailStep>,
    calculation: &mut Calculation,
) -> Result<Date, DeadlineError> {
    let nature = request.substantive_nature.unwrap_or_default();
    let Some(reason) = calendar
        .non_working_reason(&request.court, nominal_end)
        .filter(|r| r.kind.excludes_day())
    else {
        return Ok(nominal_end);
    };

    if nature == SubstantiveNature::Extrajudicial && !is_civil_non_working(&reason, nominal_end) {
        warn_extrajudicial_not_extended(calculation, nominal_end, &reason);
        return Ok(nominal_end);
    }

    // TODO(legal): whether "feriado" in Art. 132 §1º includes Saturdays and Sundays, and whether the extension
    // applies to decadência. The unextended date is kept in the warnings so the conservative date stays visible.
    let mut candidate = nominal_end;
    for _ in 0..MAX_WALK_DAYS {
        candidate = next_day(candidate)?;
        if blocks_extension(request, calendar, nature, candidate) {
            continue;
        }

        push_extension(trail, calculation, nature, nominal_end, candidate, &reason);
        return Ok(candidate);
    }

    Err(DeadlineError::DateOutOfRange)
}

fn blocks_extension(
    request: &DeadlineRequest,
    calendar: &dyn NonWorkingDays,
    nature: SubstantiveNature,
    candidate: Date,
) -> bool {
    calendar
        .non_working_reason(&request.court, candidate)
        .is_some_and(|r| match nature {
            SubstantiveNature::Judicial => r.kind.excludes_day(),
            SubstantiveNature::Extrajudicial => is_civil_non_working(&r, candidate),
        })
}

fn warn_extrajudicial_not_extended(calculation: &mut Calculation, nominal_end: Date, reason: &NonWorkingReason) {
    push_warning(
        calculation,
        "extrajudicial_court_day_not_extended",
        format!(
            "O vencimento ({}) cai em {}, dia sem expediente apenas forense. Prazo extrajudicial só se prorroga \
             por fim de semana ou feriado civil (Código Civil, Art. 132, §1º): o vencimento fica mantido. Se esse \
             dia também for feriado civil estadual ou municipal, marque o lançamento do calendário como feriado \
             civil, e o prazo se prorrogará para o dia útil seguinte; por cautela, considere {}.",
            format_date_br(nominal_end),
            reason.description,
            format_date_br(nominal_end)
        ),
    );
}

fn push_extension(
    trail: &mut Vec<TrailStep>,
    calculation: &mut Calculation,
    nature: SubstantiveNature,
    nominal_end: Date,
    candidate: Date,
    reason: &NonWorkingReason,
) {
    let basis = match nature {
        SubstantiveNature::Judicial => "Código Civil, Art. 132, §1º; Art. 975, §1º, CPC",
        SubstantiveNature::Extrajudicial => "Código Civil, Art. 132, §1º",
    };
    trail.push(step(
        candidate,
        StepKind::Postponed,
        format!(
            "vencimento em {} ({}) — prorrogado para o dia útil seguinte",
            format_date_br(nominal_end),
            reason.description
        ),
        basis,
    ));
    push_warning(
        calculation,
        "substantive_extension_review",
        format!(
            "O vencimento nominal ({}) caiu em {}; aplicada a prorrogação do Art. 132 §1º do Código Civil. \
             A aplicação a sábados, domingos e a prazos decadenciais está em revisão jurídica: \
             por cautela, considere {} como data-limite.",
            format_date_br(nominal_end),
            reason.description,
            format_date_br(nominal_end)
        ),
    );
    if nature == SubstantiveNature::Judicial {
        warn_judicial_extension(calculation, nominal_end, candidate);
    }
}

fn warn_judicial_extension(calculation: &mut Calculation, nominal_end: Date, candidate: Date) {
    push_warning(
        calculation,
        "judicial_substantive_extension",
        format!(
            "Prazo material judicial: prorrogado até o primeiro dia útil ({}) porque o vencimento caiu em dia \
             sem expediente forense. O Art. 975, §1º, CPC prevê essa prorrogação expressamente para a ação \
             rescisória (\"férias forenses, recesso, feriados ou em dia em que não houver expediente \
             forense\"); para outros prazos de ajuizamento, como os 120 dias do mandado de segurança \
             (Lei 12.016/2009, Art. 23), a extensão decorre de entendimento jurisprudencial. Por cautela, \
             considere {}.",
            format_date_br(candidate),
            format_date_br(nominal_end)
        ),
    );
}

/// A weekend or civil holiday (Código Civil Art. 132 §1º), even when a court-only reason is reported for the day.
fn is_civil_non_working(reason: &NonWorkingReason, date: Date) -> bool {
    reason.kind.is_civil_non_working() || is_weekend(date)
}

/// The Art. 220 CPC suspension (20/12–20/01) covers procedural deadlines only (Art. 219 sole paragraph), so a
/// substantive deadline is never suspended. Two periods are told apart (#98, item 3):
/// - 20/12–06/01: most courts have no business (Lei 5.010/1966 Art. 62 I for the Justiça Federal and the higher courts;
///   local recesses such as RITJSP Art. 116 §2º). An extension happens only if the calendar records that day.
/// - 07/01–20/01: the courts are open (Art. 220 §1º) and the deadline ends on the exact day. Not said when the date
///   was extended into that period: the extension warnings explain it instead.
fn recess_warning(fatal_date: Date, extended: bool, nature: SubstantiveNature, calculation: &mut Calculation) {
    if !is_in_recess(fatal_date) {
        return;
    }
    let date = format_date_br(fatal_date);
    let courts_closed = fatal_date.month() == 12 || fatal_date.day() <= 6;

    if courts_closed && nature == SubstantiveNature::Extrajudicial {
        push_warning(
            calculation,
            "substantive_ends_in_recess",
            format!(
                "O vencimento ({date}) cai entre 20/12 e 06/01. Prazo extrajudicial: o recesso forense e o Art. 220 CPC \
                 não o prorrogam; só fim de semana ou feriado civil o prorrogam (Código Civil, Art. 132, §1º)."
            ),
        );
    } else if courts_closed {
        push_warning(
            calculation,
            "substantive_ends_in_recess",
            format!(
                "O vencimento ({date}) cai entre 20/12 e 06/01, período em que a maioria dos tribunais não tem \
                 expediente (Lei 5.010/1966, Art. 62, I, na Justiça Federal e nos Tribunais Superiores; recesso local \
                 nos demais). O Art. 220 CPC não suspende prazos materiais. Se o calendário do tribunal não registra \
                 o recesso, o vencimento não foi prorrogado: por cautela, considere {date} e confirme se o ajuizamento \
                 eletrônico é possível nesse dia."
            ),
        );
    } else if !extended {
        push_warning(
            calculation,
            "substantive_ends_in_january_suspension",
            format!(
                "O vencimento ({date}) cai entre 07/01 e 20/01: os tribunais funcionam (Art. 220 §1º CPC) e a \
                 suspensão do Art. 220 vale só para prazos processuais (Art. 219, parágrafo único). O prazo material \
                 vence no dia exato, sem prorrogação."
            ),
        );
    }
}

fn step(date: Date, kind: StepKind, description: String, legal_basis: &str) -> TrailStep {
    TrailStep {
        date,
        kind,
        description,
        legal_basis: Some(legal_basis.to_string()),
    }
}
