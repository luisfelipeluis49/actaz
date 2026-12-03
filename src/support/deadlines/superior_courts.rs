//! STF and STJ notices (#104; #81 round 2, H2–H4). The suspension days themselves are court-calendar entries seeded
//! from each court's acts (database/seeders/court_calendar.rs); these are the warnings that go with them.

use laravel::time::civil::Date;

use super::{Calculation, DeadlineKind, DeadlineRequest, TriggerKind, push_warning};

/// CNJ segment `J = 1`: Supremo Tribunal Federal (Res. CNJ 65/2008).
pub const STF_SEGMENT: u8 = 1;
/// CNJ segment `J = 3`: Superior Tribunal de Justiça.
pub const STJ_SEGMENT: u8 = 3;

/// H4: the warning text decided in #81 round 2, verbatim.
const STF_VACATION: &str = "Férias coletivas no STF (RISTF art. 105): prazos cíveis suspensos, mas prazos penais e \
                            urgentes correm normalmente — confira o calendário oficial do STF.";
/// The same treatment for the STJ (#104), citing its own rules: RISTJ arts. 81 and 106; LC 35/1979, Art. 66 §1º.
const STJ_VACATION: &str = "Férias forenses no STJ (RISTJ arts. 81 e 106): prazos cíveis suspensos, mas prazos penais \
                            e urgentes podem correr normalmente — confira o calendário oficial do STJ.";
/// H3: the reminder decided in #81 round 2, verbatim.
const STF_DJ_DO_DIA: &str = "No STF, 'DJ do dia' é tratado como data de publicação (Res. STF 700/2020, art. 3º); \
                             confirme a data de publicação na certidão do DJe.";
/// H2: Res. STF 700/2020, art. 3º §1º and §2º, II–III.
const STF_PERSONAL_INTIMATION: &str = "No STF, o prazo do advogado particular corre da publicação no DJe (Res. STF \
                                       700/2020, art. 3º, §1º). Intimação eletrônica e ciência tácita (Lei \
                                       11.419/2006, art. 5º) valem só para a parte com prerrogativa de intimação \
                                       pessoal (art. 3º, §2º, III): confirme que é o caso.";

pub(super) fn warnings(request: &DeadlineRequest, calculation: &mut Calculation) {
    let segment = request.court.segment;
    if segment == Some(STF_SEGMENT) {
        if request.trigger_kind == TriggerKind::Publication {
            push_warning(calculation, "stf_dj_do_dia", STF_DJ_DO_DIA.to_string());
        }
        if request.trigger_kind.is_portal() {
            push_warning(
                calculation,
                "stf_personal_intimation",
                STF_PERSONAL_INTIMATION.to_string(),
            );
        }
    }

    if request.kind != DeadlineKind::Procedural {
        return;
    }
    let from = calculation.start_date.min(calculation.fatal_date);
    let to = calculation.start_date.max(calculation.fatal_date);
    match segment {
        Some(STF_SEGMENT) if touches_vacation(from, to) => {
            push_warning(calculation, "stf_collective_vacation", STF_VACATION.to_string());
        }
        Some(STJ_SEGMENT) if touches_vacation(from, to) => {
            push_warning(calculation, "stj_collective_vacation", STJ_VACATION.to_string());
        }
        _ => {}
    }
}

/// Whether `from..=to` meets 21/01–31/01 or 02/07–31/07 of any year (H4: the férias outside the recess).
pub fn touches_vacation(from: Date, to: Date) -> bool {
    (from.year()..=to.year()).any(|year| {
        let periods = [((1, 21), (1, 31)), ((7, 2), (7, 31))];
        periods.into_iter().any(
            |((m1, d1), (m2, d2))| match (Date::new(year, m1, d1), Date::new(year, m2, d2)) {
                (Ok(start), Ok(end)) => start <= to && from <= end,
                _ => false,
            },
        )
    })
}
