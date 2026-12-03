use laravel::auth::policy;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::{Timestamp, civil};

use crate::models::User;
use crate::models::hearing::{CASES_MANAGE_PERMISSION, CASES_VIEW_PERMISSION};
use crate::models::task::has_permission;
use crate::support::deadlines::{DeadlineKind, LengthUnit};

pub const EXAMINATION_STATUSES: [&str; 4] = ["appointed", "scheduled", "report_filed", "concluded"];

/// A court-ordered expert examination (perícia, Arts. 464–480 CPC). See `docs/domain/hearings.md`.
#[model]
pub struct ExpertExamination {
    pub id: i64,
    pub firm_id: i64,
    pub legal_case_id: i64,
    pub responsible_user_id: Option<i64>,
    pub created_by_id: Option<i64>,
    pub expert_name: String,
    pub specialty: Option<String>,
    /// Date of the despacho de nomeação (Art. 465 caput). Not the intimation date that starts Art. 465 §1º.
    pub appointment_order_date: Option<civil::Date>,
    /// Date and place of the examination (Art. 474), stored in UTC.
    pub examination_at: Option<Timestamp>,
    pub examination_place: Option<String>,
    /// Report deadline exactly as fixed by the judge (Art. 465 caput, Art. 477 caput). Typed in, never computed.
    pub report_due_on: Option<civil::Date>,
    pub assistant_expert_name: Option<String>,
    pub fee_cents: Option<i64>,
    #[default]
    pub currency: String,
    /// One of [`EXAMINATION_STATUSES`].
    #[default]
    pub status: String,
    pub notes: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Deadlines a lawyer may derive from an expert examination. Only the rule's fixed parts live here; the engine
/// (#24) computes every date from the trigger the user confirms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DerivedDeadlineRule {
    /// Art. 465 §1º CPC: "Incumbe às partes, dentro de 15 (quinze) dias contados da intimação do despacho de
    /// nomeação do perito: I - arguir o impedimento ou a suspeição do perito, se for o caso; II - indicar
    /// assistente técnico; III - apresentar quesitos."
    QuestionsAndAssistant,
    /// Art. 477 §1º CPC: "As partes serão intimadas para, querendo, manifestar-se sobre o laudo do perito do
    /// juízo no prazo comum de 15 (quinze) dias, podendo o assistente técnico de cada uma das partes, em igual
    /// prazo, apresentar seu respectivo parecer."
    ReportComments,
}

impl DerivedDeadlineRule {
    pub const ALL: [DerivedDeadlineRule; 2] = [Self::QuestionsAndAssistant, Self::ReportComments];

    pub fn parse(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|rule| rule.code() == code)
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::QuestionsAndAssistant => "art_465_1",
            Self::ReportComments => "art_477_1",
        }
    }

    pub fn legal_basis(self) -> &'static str {
        match self {
            Self::QuestionsAndAssistant => "Art. 465 §1º CPC",
            Self::ReportComments => "Art. 477 §1º CPC",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::QuestionsAndAssistant => "Quesitos, assistente técnico e impedimento/suspeição do perito",
            Self::ReportComments => "Manifestação sobre o laudo pericial e parecer do assistente técnico",
        }
    }

    /// The event the user must date: the engine counts from it, never from the order or filing date.
    pub fn trigger_event(self) -> &'static str {
        match self {
            Self::QuestionsAndAssistant => "intimação do despacho de nomeação do perito",
            Self::ReportComments => "intimação para manifestação sobre o laudo",
        }
    }

    /// Both are procedural deadlines of 15 days, counted in business days (Art. 219 CPC).
    pub fn length(self) -> u32 {
        15
    }

    pub fn kind(self) -> DeadlineKind {
        DeadlineKind::Procedural
    }

    pub fn unit(self) -> LengthUnit {
        LengthUnit::BusinessDays
    }
}

pub struct ExpertExaminationPolicy;

#[policy]
impl ExpertExaminationPolicy {
    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        has_permission(user.id, firm_id, CASES_VIEW_PERMISSION).await
    }

    pub async fn view(user: &User, examination: &ExpertExamination) -> bool {
        has_permission(user.id, examination.firm_id, CASES_VIEW_PERMISSION).await
    }

    pub async fn create(user: &User, firm_id: i64) -> bool {
        has_permission(user.id, firm_id, CASES_MANAGE_PERMISSION).await
    }

    pub async fn update(user: &User, examination: &ExpertExamination) -> bool {
        has_permission(user.id, examination.firm_id, CASES_MANAGE_PERMISSION).await
    }

    pub async fn delete(user: &User, examination: &ExpertExamination) -> bool {
        has_permission(user.id, examination.firm_id, CASES_MANAGE_PERMISSION).await
    }
}

#[factory(ExpertExamination)]
pub struct ExpertExaminationFactory;

impl ExpertExaminationFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<ExpertExamination> {
        create!(ExpertExamination {
            firm_id: 1,
            legal_case_id: 1,
            expert_name: format!("Perito {}", fake.word()),
        })
    }
}
