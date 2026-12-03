use laravel::auth::policy;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::{Dates, Timestamp, ToSpan};

use crate::models::User;
use crate::models::task::has_permission;

pub const CASES_VIEW_PERMISSION: &str = "law.cases.view";
pub const CASES_MANAGE_PERMISSION: &str = "law.cases.manage";

/// `conciliation` is the conciliação/mediação hearing of Art. 334 CPC; `instruction` the audiência de instrução e
/// julgamento (Arts. 358 ff. CPC); `oral_argument` a sustentação oral before a court (Art. 937 CPC).
pub const HEARING_TYPES: [&str; 4] = ["conciliation", "instruction", "oral_argument", "other"];
pub const HEARING_MODES: [&str; 3] = ["in_person", "virtual", "hybrid"];
pub const HEARING_STATUSES: [&str; 4] = ["scheduled", "held", "postponed", "cancelled"];

/// A hearing (audiência) of a case. Stored in UTC, shown in America/Sao_Paulo. See `docs/domain/hearings.md`.
#[model]
pub struct Hearing {
    pub id: i64,
    pub firm_id: i64,
    pub legal_case_id: i64,
    pub responsible_user_id: Option<i64>,
    pub created_by_id: Option<i64>,
    /// One of [`HEARING_TYPES`].
    pub hearing_type: String,
    pub starts_at: Timestamp,
    pub ends_at: Option<Timestamp>,
    /// One of [`HEARING_MODES`].
    pub mode: String,
    pub location: Option<String>,
    pub link: Option<String>,
    /// One of [`HEARING_STATUSES`].
    #[default]
    pub status: String,
    pub outcome_notes: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// pt-BR label of a hearing type, used where the server builds a title (the agenda).
pub fn hearing_type_label(hearing_type: &str) -> &'static str {
    match hearing_type {
        "conciliation" => "Audiência de conciliação/mediação",
        "instruction" => "Audiência de instrução e julgamento",
        "oral_argument" => "Sustentação oral",
        _ => "Audiência",
    }
}

pub struct HearingPolicy;

#[policy]
impl HearingPolicy {
    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        has_permission(user.id, firm_id, CASES_VIEW_PERMISSION).await
    }

    pub async fn view(user: &User, hearing: &Hearing) -> bool {
        has_permission(user.id, hearing.firm_id, CASES_VIEW_PERMISSION).await
    }

    pub async fn create(user: &User, firm_id: i64) -> bool {
        has_permission(user.id, firm_id, CASES_MANAGE_PERMISSION).await
    }

    pub async fn update(user: &User, hearing: &Hearing) -> bool {
        has_permission(user.id, hearing.firm_id, CASES_MANAGE_PERMISSION).await
    }

    pub async fn delete(user: &User, hearing: &Hearing) -> bool {
        has_permission(user.id, hearing.firm_id, CASES_MANAGE_PERMISSION).await
    }
}

#[factory(Hearing)]
pub struct HearingFactory;

impl HearingFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<Hearing> {
        let starts_at = laravel::now().plus(7.days());
        create!(Hearing {
            firm_id: 1,
            legal_case_id: 1,
            hearing_type: "conciliation",
            starts_at: starts_at.timestamp(),
            mode: "virtual",
            link: Some("https://videoconferencia.example.jus.br/sala/1".to_string()),
        })
    }
}

/// Deadlines counted **backwards** from a hearing (#103, F4; #81 round 2). Each one is created by an explicit user
/// action, through the engine (`TriggerKind::BackwardFromEvent`): the hearing day is excluded and N business days are
/// counted back, never moving the date later. Statutory text: docs/domain/hearings.md §1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HearingDeadlineRule {
    /// Art. 334 §5º CPC: "o réu deverá fazê-lo, por petição, apresentada com 10 (dez) dias de antecedência, contados
    /// da data da audiência." (the defendant's notice of no interest in settlement).
    DefendantNoSettlement,
    /// Art. 477, caput, CPC: "O perito protocolará o laudo em juízo, no prazo fixado pelo juiz, pelo menos 20 (vinte)
    /// dias antes da audiência de instrução e julgamento."
    ExpertReport,
    /// Art. 477 §4º CPC: "O perito ou o assistente técnico será intimado por meio eletrônico, com pelo menos 10 (dez)
    /// dias de antecedência da audiência."
    ExpertSummons,
    /// Art. 455 §1º CPC: "A intimação deverá ser realizada por carta com aviso de recebimento, cumprindo ao advogado
    /// juntar aos autos, com antecedência de pelo menos 3 (três) dias da data da audiência, cópia da correspondência de
    /// intimação e do comprovante de recebimento."
    WitnessSummonsProof,
}

impl HearingDeadlineRule {
    pub const ALL: [Self; 4] = [
        Self::DefendantNoSettlement,
        Self::ExpertReport,
        Self::ExpertSummons,
        Self::WitnessSummonsProof,
    ];

    pub fn parse(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|rule| rule.code() == code)
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::DefendantNoSettlement => "art_334_5",
            Self::ExpertReport => "art_477_caput",
            Self::ExpertSummons => "art_477_4",
            Self::WitnessSummonsProof => "art_455_1",
        }
    }

    pub fn legal_basis(self) -> &'static str {
        match self {
            Self::DefendantNoSettlement => "Art. 334 §5º CPC",
            Self::ExpertReport => "Art. 477, caput, CPC",
            Self::ExpertSummons => "Art. 477 §4º CPC",
            Self::WitnessSummonsProof => "Art. 455 §1º CPC",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::DefendantNoSettlement => "Réu: petição de desinteresse na autocomposição",
            Self::ExpertReport => "Perito: protocolo do laudo",
            Self::ExpertSummons => "Intimação do perito ou assistente técnico para esclarecimentos",
            Self::WitnessSummonsProof => "Advogado: juntar a carta de intimação da testemunha e o AR",
        }
    }

    /// Who must act by the date.
    pub fn actor(self) -> &'static str {
        match self {
            Self::DefendantNoSettlement => "réu",
            Self::ExpertReport => "perito",
            Self::ExpertSummons => "perito ou assistente técnico (intimação)",
            Self::WitnessSummonsProof => "advogado da parte",
        }
    }

    /// Business days before the hearing.
    pub fn length(self) -> u32 {
        match self {
            Self::DefendantNoSettlement | Self::ExpertSummons => 10,
            Self::ExpertReport => 20,
            Self::WitnessSummonsProof => 3,
        }
    }

    /// The hearing type the rule belongs to: the Art. 334 conciliation, or the instruction hearing.
    pub fn hearing_type(self) -> &'static str {
        match self {
            Self::DefendantNoSettlement => "conciliation",
            Self::ExpertReport | Self::ExpertSummons | Self::WitnessSummonsProof => "instruction",
        }
    }
}
