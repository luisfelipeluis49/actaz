use laravel::prelude::Enum;
use laravel::time::{ToSpan, civil::Date};
use serde::{Deserialize, Serialize};

use super::{CalendarEntryRef, CourtRef};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum DeadlineKind {
    /// Prazo processual: business days (Art. 219 CPC).
    Procedural,
    /// Prazo processual penal: calendar days (CPP Art. 798), #519.
    Criminal,
    /// Prazo material, prescricional or decadencial: Código Civil Art. 132.
    Substantive,
}

/// Whether a substantive deadline is met by filing a case in court or by an act outside court (#98, item 2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum SubstantiveNature {
    /// Met by filing a case, e.g. the decadência of the mandado de segurança (Lei 12.016/2009, Art. 23) or of the
    /// ação rescisória (Art. 975 CPC). Extended past any day without court business (Art. 975 §1º CPC). The default,
    /// and the reading of every substantive deadline stored before rule version `2026-12-03.6`.
    #[default]
    Judicial,
    /// Met outside court (e.g. a contractual notice). Extended only past weekends and civil holidays (CC Art. 132 §1º).
    Extrajudicial,
}

impl SubstantiveNature {
    pub fn label_pt(self) -> &'static str {
        match self {
            Self::Judicial => "judicial (ajuizamento)",
            Self::Extrajudicial => "extrajudicial",
        }
    }
}

/// What the person answered about CPP Art. 798-A, which suspends criminal deadlines from 20/12 to 20/01 except in three
/// cases (#519). Without an answer the engine does not suspend: the earlier date.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum RecessRule {
    /// No exception applies: the days from 20/12 to 20/01 are not counted.
    Suspended,
    /// I: "que envolvam réus presos, nos processos vinculados a essas prisões".
    Custody,
    /// II: "nos procedimentos regidos pela Lei nº 11.340, de 7 de agosto de 2006 (Lei Maria da Penha)".
    MariaDaPenha,
    /// III: "nas medidas consideradas urgentes, mediante despacho fundamentado do juízo competente".
    Urgent,
}

impl RecessRule {
    pub fn legal_basis(self) -> &'static str {
        match self {
            Self::Suspended => "Art. 798-A, caput, CPP",
            Self::Custody => "Art. 798-A, I, CPP",
            Self::MariaDaPenha => "Art. 798-A, II, CPP",
            Self::Urgent => "Art. 798-A, III, CPP",
        }
    }

    pub fn label_pt(self) -> &'static str {
        match self {
            Self::Suspended => "nenhuma exceção",
            Self::Custody => "réu preso",
            Self::MariaDaPenha => "Lei Maria da Penha",
            Self::Urgent => "medida urgente",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum TriggerKind {
    /// Date the notice became available in the electronic gazette (DJe/DJEN).
    Availability,
    /// Publication date (already the first business day after availability).
    Publication,
    /// Date of an intimation such as an electronic consultation (Lei 11.419/2006, Art. 5º §1º).
    Intimation,
    /// Date an electronic intimation was sent; deemed received 10 calendar days later (Art. 5º §3º).
    TacitElectronic,
    /// The user states the start day (dia do começo) directly.
    Manual,
    /// Date the party confirmed receipt of an electronic citation (CPC Art. 231 IX; Res. CNJ 455/2022 Art. 20 §3º-B):
    /// the response deadline starts to run on the 5th business day after it (#98, item 5).
    ElectronicCitationConfirmed,
    /// The date of an event (a hearing) the act must precede: the deadline is counted **backwards** from it, the event
    /// day excluded, in business days, and never moved later (#103, F4; e.g. CPC Art. 334 §5º, "com 10 (dez) dias de
    /// antecedência, contados da data da audiência").
    BackwardFromEvent,
}

impl TriggerKind {
    /// Triggers that come from an electronic portal (Domicílio Judicial Eletrônico or the court's own system), as
    /// opposed to the DJe/DJEN gazette (#103, F3).
    pub fn is_portal(self) -> bool {
        matches!(
            self,
            Self::Intimation | Self::TacitElectronic | Self::ElectronicCitationConfirmed
        )
    }

    /// Triggers that come from the electronic gazette (DJe/DJEN).
    pub fn is_gazette(self) -> bool {
        matches!(self, Self::Availability | Self::Publication)
    }
}

/// The second channel of the same act (#103, F3): the intimation through a portal (Domicílio Judicial Eletrônico or
/// the court's system) when the act was also published in the DJEN. Both dates are computed and the earlier one is
/// the fatal date (Tema 1.180 STJ × Res. CNJ 455/2022; earlier date when in doubt). The portal integration (#82)
/// fills it from the Domicílio.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlternateTrigger {
    pub kind: TriggerKind,
    pub date: Date,
}

impl AlternateTrigger {
    /// The same portal date for a deadline of this kind. Criminal procedure has no electronic citation with its own start
    /// (Lei 11.419/2006, Art. 6º): the day it was confirmed is the day of the notice (CPP Art. 798, § 5º).
    pub fn for_kind(self, kind: DeadlineKind) -> Self {
        let citation = self.kind == TriggerKind::ElectronicCitationConfirmed;
        if kind == DeadlineKind::Criminal && citation {
            return Self {
                kind: TriggerKind::Manual,
                ..self
            };
        }
        self
    }

    /// Whether it can stand next to a gazette date: an intimation in a portal, or the day of the notice in a criminal
    /// case. Substantive deadlines have no second channel.
    pub fn fits(self, kind: DeadlineKind) -> bool {
        match kind {
            DeadlineKind::Procedural => self.kind.is_portal(),
            DeadlineKind::Criminal => self.kind.is_portal() || self.kind == TriggerKind::Manual,
            DeadlineKind::Substantive => false,
        }
    }
}

/// Which channel's date became the fatal date when a deadline has an [`AlternateTrigger`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdoptedChannel {
    /// The main trigger (the DJe/DJEN).
    Primary,
    /// The portal intimation.
    Alternate,
}

/// Both channels' results, stored with the calculation (#103, F3).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelComparison {
    pub adopted: AdoptedChannel,
    pub primary_trigger_kind: TriggerKind,
    pub primary_trigger_date: Date,
    pub primary_fatal_date: Date,
    pub alternate_trigger_kind: TriggerKind,
    pub alternate_trigger_date: Date,
    pub alternate_fatal_date: Date,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum LengthUnit {
    BusinessDays,
    Days,
    Months,
    Years,
}

/// Why a procedural deadline is doubled. Always chosen by the user, never inferred.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum DoubledReason {
    /// Art. 180 CPC.
    PublicProsecutor,
    /// Art. 183 CPC.
    PublicTreasury,
    /// Art. 186 CPC.
    PublicDefender,
    /// Art. 229 CPC.
    CoPartiesDistinctCounsel,
}

impl DoubledReason {
    pub fn legal_basis(self) -> &'static str {
        match self {
            Self::PublicProsecutor => "Art. 180 CPC",
            Self::PublicTreasury => "Art. 183 CPC",
            Self::PublicDefender => "Art. 186 CPC",
            Self::CoPartiesDistinctCounsel => "Art. 229 CPC",
        }
    }

    pub fn label_pt(self) -> &'static str {
        match self {
            Self::PublicProsecutor => "Ministério Público",
            Self::PublicTreasury => "Fazenda Pública",
            Self::PublicDefender => "Defensoria Pública",
            Self::CoPartiesDistinctCounsel => "Litisconsortes com procuradores distintos",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeadlineRequest {
    pub kind: DeadlineKind,
    pub trigger_kind: TriggerKind,
    pub trigger_date: Date,
    pub length: u32,
    pub unit: LengthUnit,
    pub doubled_reason: Option<DoubledReason>,
    /// Substantive deadlines only; `None` means [`SubstantiveNature::Judicial`] (#98). Ignored for procedural ones.
    pub substantive_nature: Option<SubstantiveNature>,
    pub court: CourtRef,
    /// Business days between the internal target (`soft_deadline`) and the fatal date.
    pub soft_offset_days: u32,
    /// The portal intimation of the same act, when it also came through the DJEN (#103, F3). `None` for every
    /// deadline stored before rule version `2026-12-04.5`.
    pub alternate_trigger: Option<AlternateTrigger>,
    /// Criminal deadlines only (#519); ignored for the others.
    pub recess: Option<RecessRule>,
}

impl DeadlineRequest {
    /// The answer to store: only a criminal deadline has one.
    pub fn recess_answer(&self) -> Option<RecessRule> {
        self.recess.filter(|_| self.kind == DeadlineKind::Criminal)
    }

    /// First day the calendar must cover for this request: backward deadlines walk back from the event, and a
    /// portal trigger may come before the DJEN one. Loading less would drop holidays and give a **later** backward
    /// date (#103, F4).
    pub fn calendar_from(&self) -> Date {
        let mut from = self.trigger_date;
        if let Some(alternate) = self.alternate_trigger {
            from = from.min(alternate.date);
        }
        if self.trigger_kind == TriggerKind::BackwardFromEvent {
            // N business days back, plus the Art. 220 recess and a year of holidays and suspensions as margin.
            let margin = i64::from(self.length).saturating_mul(2).saturating_add(400);
            from = from.checked_sub(margin.days()).unwrap_or(from);
        }
        from
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepKind {
    Trigger,
    Publication,
    StartDay,
    Counted,
    Skipped,
    Suspended,
    Postponed,
    Doubled,
    Fatal,
    SoftTarget,
}

/// One line of the calculation trail (memória de cálculo). Descriptions are user-facing pt-BR.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrailStep {
    pub date: Date,
    pub kind: StepKind,
    pub description: String,
    pub legal_basis: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Warning {
    pub code: String,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Calculation {
    pub fatal_date: Date,
    pub soft_date: Date,
    /// The excluded start day (dia do começo) after every adjustment.
    pub start_date: Date,
    pub publication_date: Option<Date>,
    pub effective_length: u32,
    pub trail: Vec<TrailStep>,
    pub warnings: Vec<Warning>,
    pub rule_version: String,
    /// Per-court calendar entry revisions in force during the calculation window (#25). Empty for national-only
    /// calendars and for calculations stored before rule version `2026-12-03.2`.
    #[serde(default)]
    pub calendar_entries: Vec<CalendarEntryRef>,
    /// Both channels' fatal dates when the request had an [`AlternateTrigger`] (#103, F3).
    #[serde(default)]
    pub channels: Option<ChannelComparison>,
}

impl Calculation {
    pub fn has_warning(&self, code: &str) -> bool {
        self.warnings.iter().any(|w| w.code == code)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DeadlineError {
    #[error("Prazos processuais são contados em dias úteis (Art. 219 CPC).")]
    ProceduralRequiresBusinessDays,
    #[error("Prazos processuais penais são contados em dias corridos (Art. 798 CPP).")]
    CriminalRequiresCalendarDays,
    #[error(
        "No processo penal só a Defensoria Pública tem prazo em dobro (LC 80/1994, Arts. 44, I, 89, I, e 128, I). As \
         hipóteses do CPC não se aplicam."
    )]
    CriminalDoubling,
    #[error(
        "A citação do réu em processo penal não é feita por meio eletrônico (Lei 11.419/2006, Art. 6º). Informe o dia em \
         que ele foi citado."
    )]
    CriminalElectronicCitation,
    #[error("Prazos materiais são contados em dias corridos, meses ou anos (Art. 132 do Código Civil).")]
    SubstantiveRequiresCalendarUnit,
    #[error(
        "A contagem em dobro só se aplica a prazos processuais (Arts. 180, 183, 186 e 229 CPC); prazos materiais, \
         como decadência e prescrição, nunca são dobrados."
    )]
    DoublingRequiresProcedural,
    #[error("O prazo deve ter entre 1 e 3650 unidades.")]
    InvalidLength,
    #[error("A data calculada está fora do intervalo suportado.")]
    DateOutOfRange,
    #[error(
        "A intimação pelo portal (Domicílio Judicial Eletrônico ou sistema do tribunal) só se combina com um prazo \
         processual cujo marco inicial seja a disponibilização ou a publicação no DJe/DJEN."
    )]
    InvalidAlternateTrigger,
    #[error("A contagem para trás a partir de uma audiência vale só para prazos processuais em dias úteis, sem dobra.")]
    InvalidBackwardDeadline,
}
