//! A fatal date that comes from a decision, not from a count (#519, ADR 0097): the judge gives more time, accepts just
//! cause, suspends the time, or fixes a date. The count that stood before stays in the trail, and the new date enters
//! with the article that allows it. Texts read at planalto.gov.br (`docs/domain/legal-references.md`).

use laravel::time::civil::Date;
use serde::{Deserialize, Serialize};

use super::{
    Calculation, CourtRef, DeadlineError, DeadlineKind, NonWorkingDays, RULE_VERSION, StepKind, TrailStep, Warning,
    format_date_br, soft_target,
};

/// Why the date is not the counted one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, laravel::prelude::Enum)]
#[serde(rename_all = "snake_case")]
pub enum HandBasis {
    /// Art. 139, VI and parágrafo único: "somente pode ser determinada antes de encerrado o prazo regular".
    JudgeExtension,
    /// Art. 223 §2º: "o juiz permitirá à parte a prática do ato no prazo que lhe assinar".
    JustCause,
    /// Art. 221: the rest of the time is given back when the suspension ends.
    Suspension,
    /// Art. 218 §1º: "Quando a lei for omissa, o juiz determinará os prazos".
    JudgeFixed,
    /// Art. 191: the calendar agreed by the judge and the parties binds them.
    AgreedCalendar,
    /// Anything else; whoever changed the date names the ground in the reason, which the history keeps.
    Other,
}

pub const HAND_BASES: [HandBasis; 6] = [
    HandBasis::JudgeExtension,
    HandBasis::JustCause,
    HandBasis::Suspension,
    HandBasis::JudgeFixed,
    HandBasis::AgreedCalendar,
    HandBasis::Other,
];

impl HandBasis {
    /// The named grounds are rules of civil procedure. A limitation period (decadência, prescrição) is not a
    /// procedural time, so its date only changes with a ground the person names (`Other`). In criminal procedure the
    /// time is "peremptório" and stops only for the reasons of CPP Art. 798 §4º (#519).
    /// TODO(legal): whether CPC arts. 139 VI, 191, 218 §1º and 223 apply there through CPP Art. 3º.
    pub fn applies_to(self, kind: DeadlineKind) -> bool {
        match kind {
            DeadlineKind::Procedural => true,
            DeadlineKind::Criminal => matches!(self, Self::Suspension | Self::Other),
            DeadlineKind::Substantive => self == Self::Other,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::JudgeExtension => "prazo dilatado por decisão do juiz",
            Self::JustCause => "novo prazo por justa causa",
            Self::Suspension => "prazo suspenso e devolvido",
            Self::JudgeFixed => "prazo fixado pelo juiz",
            Self::AgreedCalendar => "data do calendário processual",
            Self::Other => "outro fundamento",
        }
    }

    /// In a labour court the CLT comes first where it has its own rule (art. 775 §1º I and §2º: the court extends the
    /// time it finds necessary); the CPC enters through CLT art. 769 (#429).
    pub fn legal_basis(self, kind: DeadlineKind, court: &CourtRef) -> &'static str {
        if kind == DeadlineKind::Criminal && self == Self::Suspension {
            return "Art. 798, § 4º, CPP";
        }
        if court.is_labour_justice() {
            return self.labour_basis();
        }
        match self {
            Self::JudgeExtension => "Art. 139, VI e parágrafo único, CPC",
            Self::JustCause => "Art. 223, §§ 1º e 2º, CPC",
            Self::Suspension => "Art. 221 CPC",
            Self::JudgeFixed => "Art. 218, § 1º, CPC",
            Self::AgreedCalendar => "Art. 191 CPC",
            Self::Other => "Fundamento no motivo da alteração",
        }
    }

    fn labour_basis(self) -> &'static str {
        match self {
            Self::JudgeExtension => {
                "Art. 775, § 1º, I, e § 2º, CLT; Art. 139, VI e parágrafo único, CPC c/c art. 769 CLT"
            }
            Self::JustCause => "Art. 223, §§ 1º e 2º, CPC c/c art. 769 CLT",
            Self::Suspension => "Art. 221 CPC c/c art. 769 CLT",
            Self::JudgeFixed => "Art. 218, § 1º, CPC c/c art. 769 CLT",
            Self::AgreedCalendar => "Art. 191 CPC c/c art. 769 CLT",
            Self::Other => "Fundamento no motivo da alteração",
        }
    }
}

/// The date someone read in the decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HandDate {
    pub fatal: Date,
    pub basis: HandBasis,
    pub soft_offset_days: u32,
}

/// The calculation of a deadline whose date was set by hand. The fatal date is never moved: a day without court work
/// gives a warning, because the decision may name that very day and the later date must not be presumed.
pub fn set_by_hand(
    counted: Option<Calculation>,
    hand: HandDate,
    (kind, court): (DeadlineKind, &CourtRef),
    calendar: &dyn NonWorkingDays,
) -> Result<Calculation, DeadlineError> {
    let (soft_date, _) = soft_target(hand.fatal, hand.soft_offset_days, Date::MIN, court, calendar)?;
    let mut trail = counted.as_ref().map(|c| earlier_steps(&c.trail)).unwrap_or_default();
    trail.push(TrailStep {
        date: hand.fatal,
        kind: StepKind::Fatal,
        description: format!("prazo fatal definido à mão — {}", hand.basis.label()),
        legal_basis: Some(hand.basis.legal_basis(kind, court).to_string()),
    });
    trail.push(TrailStep {
        date: soft_date,
        kind: StepKind::SoftTarget,
        description: format!(
            "prazo interno — {} dia(s) útil(eis) antes do vencimento",
            hand.soft_offset_days
        ),
        legal_basis: None,
    });
    Ok(Calculation {
        fatal_date: hand.fatal,
        soft_date,
        start_date: counted.as_ref().map_or(hand.fatal, |c| c.start_date),
        publication_date: counted.as_ref().and_then(|c| c.publication_date),
        effective_length: counted.as_ref().map_or(0, |c| c.effective_length),
        trail,
        warnings: warnings(counted.as_ref(), hand, court, calendar),
        rule_version: RULE_VERSION.to_string(),
        calendar_entries: calendar.entry_refs(court, soft_date, hand.fatal),
        channels: None,
    })
}

/// The steps that led to the former date, which is no longer the due date.
fn earlier_steps(trail: &[TrailStep]) -> Vec<TrailStep> {
    trail
        .iter()
        .filter(|step| step.kind != StepKind::SoftTarget)
        .cloned()
        .map(|mut step| {
            if step.kind == StepKind::Fatal {
                step.kind = StepKind::Postponed;
                step.description = format!("vencimento anterior, substituído ({})", step.description);
            }
            step
        })
        .collect()
}

fn warnings(
    counted: Option<&Calculation>,
    hand: HandDate,
    court: &CourtRef,
    calendar: &dyn NonWorkingDays,
) -> Vec<Warning> {
    let mut message =
        "Data definida à mão, sem contagem: confira a decisão nos autos. Mudanças do calendário forense não \
         propõem nova data para este prazo."
            .to_string();
    if let Some(counted) = counted.filter(|c| c.fatal_date < hand.fatal) {
        message.push_str(&format!(
            " Ela é posterior à data anterior ({}).",
            format_date_br(counted.fatal_date)
        ));
    }
    let mut warnings = vec![Warning {
        code: "date_set_by_hand".to_string(),
        message,
    }];
    if let Some(reason) = calendar.non_working_reason(court, hand.fatal) {
        warnings.push(Warning {
            code: "hand_date_without_court_work".to_string(),
            message: format!(
                "Em {} não há expediente forense normal ({}). A data não foi prorrogada: protocole antes ou confirme o \
                 vencimento na decisão.",
                format_date_br(hand.fatal),
                reason.description
            ),
        });
    }
    warnings
}

#[cfg(test)]
mod tests {
    use laravel::time::civil::date;

    use super::super::{DeadlineRequest, FixtureCalendar, LengthUnit, NationalCalendar, TriggerKind, calculate};
    use super::*;

    fn counted(calendar: &dyn NonWorkingDays) -> Calculation {
        let request = DeadlineRequest {
            kind: DeadlineKind::Procedural,
            trigger_kind: TriggerKind::Availability,
            trigger_date: date(2026, 9, 4),
            length: 15,
            unit: LengthUnit::BusinessDays,
            doubled_reason: None,
            substantive_nature: None,
            court: CourtRef::unknown(),
            soft_offset_days: 2,
            alternate_trigger: None,
            recess: None,
        };
        calculate(&request, calendar).expect("calculation")
    }

    fn hand(fatal: Date) -> HandDate {
        HandDate {
            fatal,
            basis: HandBasis::JudgeExtension,
            soft_offset_days: 2,
        }
    }

    #[test]
    fn the_new_date_enters_with_its_article_and_the_old_count_stays() {
        // Counted: Tue 29/09/2026. The judge gives time until Fri 09/10/2026; two business days before: Wed 07/10.
        let calendar = FixtureCalendar::weekends_only();
        let before = counted(&calendar);
        let steps_before = before.trail.len();
        let after = set_by_hand(
            Some(before.clone()),
            hand(date(2026, 10, 9)),
            (DeadlineKind::Procedural, &CourtRef::unknown()),
            &calendar,
        )
        .unwrap();

        assert_eq!(
            (after.fatal_date, after.soft_date),
            (date(2026, 10, 9), date(2026, 10, 7))
        );
        assert_eq!(
            after.trail.len(),
            steps_before + 1,
            "one new due date, one new internal date"
        );
        let fatal: Vec<_> = after.trail.iter().filter(|s| s.kind == StepKind::Fatal).collect();
        assert_eq!(fatal.len(), 1);
        assert_eq!(
            fatal[0].legal_basis.as_deref(),
            Some("Art. 139, VI e parágrafo único, CPC")
        );
        assert!(
            after
                .trail
                .iter()
                .any(|s| s.date == before.fatal_date && s.description.contains("vencimento anterior"))
        );
        assert!(after.has_warning("date_set_by_hand"));
        assert!(!after.has_warning("hand_date_without_court_work"));
    }

    #[test]
    fn a_day_without_court_work_is_warned_about_and_never_moved() {
        // Mon 12/10/2026 is a national holiday (Lei 6.802/1980).
        let day = date(2026, 10, 12);
        let after = set_by_hand(
            None,
            hand(day),
            (DeadlineKind::Procedural, &CourtRef::unknown()),
            &NationalCalendar,
        )
        .unwrap();
        assert_eq!(after.fatal_date, day);
        assert!(after.has_warning("hand_date_without_court_work"));
        assert_eq!(after.effective_length, 0, "nothing was counted");
    }

    #[test]
    fn every_ground_has_an_article_and_a_labour_court_names_the_clt() {
        let labour = CourtRef::parse("5.02").expect("a labour court");
        for basis in HAND_BASES {
            assert!(
                !basis.label().is_empty()
                    && !basis
                        .legal_basis(DeadlineKind::Procedural, &CourtRef::unknown())
                        .contains("CLT")
            );
            assert_eq!(
                basis.legal_basis(DeadlineKind::Procedural, &labour).contains("CLT"),
                basis != HandBasis::Other
            );
        }
    }
}
