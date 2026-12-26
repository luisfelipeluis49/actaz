//! Domicílio Judicial Eletrônico for client companies (#82, ADR 0020). Behaviour and legal text:
//! `docs/domain/domicilio.md`.
//!
//! - [`DomicilioClient`]: a client company (a [`Contact`](crate::models::Contact) with a CNPJ), its legal nature and
//!   the three-item authorization checklist of #81 J1.
//! - [`DomicilioRepresentative`]: a member registered by the company as its representative, with an encrypted CPF.
//! - [`DomicilioCredential`]: the company's API credentials. Encrypted, one row per client, and **never revealed**
//!   (J6): the only operations are test, replace and revoke (a hard delete).
//! - [`DomicilioCommunication`]: listing metadata (J2). Content exists only after an explicit opening (J3).
//! - [`DomicilioOpening`]: the append-only log of openings (J3).

use std::fmt;

use laravel::auth::policy;
use laravel::db::{self, Condition};
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::{Timestamp, civil};
use serde::{Deserialize, Serialize};

use crate::models::{FirmUser, LegalCase, User};
use crate::support::br_documents::format_cnpj;
use crate::support::lenient_encrypted::{LenientEncrypted, Unreadable};

pub const VIEW_PERMISSION: &str = "law.domicilio.view";
pub const MANAGE_PERMISSION: &str = "law.domicilio.manage";
/// "Abrir teor da comunicação" (J3): registers ciência in the client's name.
pub const OPEN_PERMISSION: &str = "law.domicilio.open";

pub const NATURE_PRIVATE: &str = "private";
pub const NATURE_PUBLIC: &str = "public";
pub const LEGAL_NATURES: [&str; 2] = [NATURE_PRIVATE, NATURE_PUBLIC];

pub const TYPE_CITATION: &str = "citation";
pub const TYPE_INTIMATION: &str = "intimation";
pub const TYPE_NOTIFICATION: &str = "notification";
pub const TYPE_VISTA: &str = "vista";
pub const TYPE_IPTA: &str = "ipta";

/// Waiting for ciência, a case link or the end of a period.
pub const OUTCOME_PENDING: &str = "pending";
/// A deadline was created (or an existing DJEN deadline got the portal date, #103 F3).
pub const OUTCOME_DEADLINE: &str = "deadline_created";
/// J4: a private company's citation was not confirmed in 3 business days. No deadline.
pub const OUTCOME_CITATION_NOT_CONFIRMED: &str = "citation_not_confirmed";
/// The court cancelled the communication.
pub const OUTCOME_CANCELLED: &str = "cancelled";
/// Ciência was taken but the deadline could not be computed: a critical alert stays until someone acts.
pub const OUTCOME_DEADLINE_FAILED: &str = "deadline_failed";

/// J4 critical alert: fine of up to 5% (CPC Art. 246 §1º-C).
pub const ALERT_CITATION_NOT_CONFIRMED: &str = "citation_not_confirmed";
/// Ciência was taken (or deemed taken) and the communication has no case, so no deadline exists yet.
pub const ALERT_NEEDS_CASE: &str = "needs_case";
/// Ciência was taken and the engine refused the deadline.
pub const ALERT_DEADLINE_FAILED: &str = "deadline_failed";

/// Portal statuses (`ComunicacaoProcessualViewModel.status`, production OpenAPI checked 2026-12-03).
pub const STATUS_IN_PROGRESS: &str = "EM_CURSO";
pub const STATUS_CONTENT_OBTAINED: &str = "INTEIRO_TEOR_OBTIDO";
pub const STATUS_AWARE: &str = "CIENTE";
pub const STATUS_AUTOMATIC: &str = "CIENCIA_AUTOMATICA";
pub const STATUS_CANCELLED: &str = "CANCELADA";

pub const SUBJECT_CLIENT: &str = "DomicilioClient";
pub const SUBJECT_COMMUNICATION: &str = "DomicilioCommunication";

#[model]
pub struct DomicilioClient {
    pub id: i64,
    pub firm_id: i64,
    pub contact_id: i64,
    /// 14 digits, check digits validated.
    pub cnpj: String,
    /// Razão social.
    pub legal_name: String,
    /// [`NATURE_PRIVATE`] or [`NATURE_PUBLIC`].
    #[default]
    pub legal_nature: String,
    pub representation_confirmed_on: Option<civil::Date>,
    pub representation_reference: Option<String>,
    pub representation_recorded_by_id: Option<i64>,
    pub authorization_signed_on: Option<civil::Date>,
    pub authorization_signed_by: Option<String>,
    pub authorization_reference: Option<String>,
    pub authorization_recorded_by_id: Option<i64>,
    pub dpa_signed_on: Option<civil::Date>,
    pub dpa_reference: Option<String>,
    pub dpa_recorded_by_id: Option<i64>,
    #[default]
    pub monitoring_enabled: bool,
    pub monitoring_changed_at: Option<Timestamp>,
    pub listed_through: Option<civil::Date>,
    pub last_listed_at: Option<Timestamp>,
    pub last_list_error: Option<String>,
    pub contract_ended_on: Option<civil::Date>,
    pub created_by_id: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl DomicilioClient {
    pub fn is_public_law(&self) -> bool {
        self.legal_nature == NATURE_PUBLIC
    }

    /// J1: all three items recorded.
    pub fn checklist_complete(&self) -> bool {
        self.representation_confirmed_on.is_some()
            && self.authorization_signed_on.is_some()
            && self
                .authorization_signed_by
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty())
            && self
                .authorization_reference
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty())
            && self.dpa_signed_on.is_some()
            && self.contract_ended_on.is_none()
    }

    pub fn formatted_cnpj(&self) -> String {
        format_cnpj(&self.cnpj)
    }

    /// `Razão Social / CNPJ`, as in Gemini's J3 confirmation text.
    pub fn display_name(&self) -> String {
        format!("{} / CNPJ {}", self.legal_name, self.formatted_cnpj())
    }

    /// The firm's client company, or 404.
    pub async fn find_for_firm(firm_id: i64, id: i64) -> laravel::Result<DomicilioClient> {
        DomicilioClient::query()
            .filter(DomicilioClient::id.eq(id) & DomicilioClient::firm_id.eq(firm_id))
            .first()
            .await?
            .ok_or_else(|| laravel::abort(404))
    }
}

#[model]
pub struct DomicilioRepresentative {
    pub id: i64,
    pub firm_id: i64,
    pub domicilio_client_id: i64,
    pub user_id: i64,
    /// 11 digits, encrypted with APP_KEY. Sent only in the `On-behalf-Of` header and stored in the opening log.
    #[serde(skip)]
    pub cpf: LenientEncrypted<String>,
    /// The CPF's last two digits, for display (`***.***.***-12`).
    pub cpf_hint: String,
    pub created_by_id: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Why nothing goes to the API: what it needs is stored, and no key opens it (#519).
pub const UNREADABLE_CPF: &str =
    "O CPF guardado do representante está ilegível. Remova o representante e cadastre-o de novo com o CPF.";
pub const UNREADABLE_SECRET: &str = "As credenciais da API guardadas estão ilegíveis. Cadastre-as de novo.";
pub const UNREADABLE_PROCESS: &str =
    "O número do processo desta comunicação está ilegível. A próxima consulta ao Domicílio traz o número de novo.";

impl DomicilioRepresentative {
    /// The CPF for the API; the inner `Err` is the reason for the user.
    pub fn cpf_for_api(&self) -> Result<&str, &'static str> {
        match self.cpf.read("domicilio_representatives", self.id) {
            Ok(Some(cpf)) => Ok(cpf.as_str()),
            Ok(None) | Err(Unreadable) => Err(UNREADABLE_CPF),
        }
    }

    pub async fn for_user(client_id: i64, user_id: i64) -> laravel::Result<Option<DomicilioRepresentative>> {
        DomicilioRepresentative::query()
            .filter(
                DomicilioRepresentative::domicilio_client_id.eq(client_id)
                    & DomicilioRepresentative::user_id.eq(user_id),
            )
            .first()
            .await
    }

    /// The representative whose CPF the listing job sends: the first one registered whose member is still active. One
    /// with an unreadable CPF is taken only when nobody else can be, so that the reason can be told.
    pub async fn for_listing(client: &DomicilioClient) -> laravel::Result<Option<DomicilioRepresentative>> {
        let representatives = DomicilioRepresentative::query()
            .filter(DomicilioRepresentative::domicilio_client_id.eq(client.id))
            .order_by(DomicilioRepresentative::id.asc())
            .get()
            .await?;
        let mut unreadable = None;
        for representative in representatives {
            let member = FirmUser::active_in_firm(representative.user_id, client.firm_id).await?;
            if member.is_none() {
                continue;
            }
            if representative.cpf_for_api().is_ok() {
                return Ok(Some(representative));
            }
            unreadable = unreadable.or(Some(representative));
        }
        Ok(unreadable)
    }
}

/// The API credentials issued to the company by the CNJ (Gestão de Clientes): OAuth2 `client_credentials`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, db::Json)]
pub struct DomicilioSecret {
    pub client_id: String,
    pub client_secret: String,
}

impl fmt::Debug for DomicilioSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DomicilioSecret([redacted])")
    }
}

#[model]
pub struct DomicilioCredential {
    pub id: i64,
    pub firm_id: i64,
    pub domicilio_client_id: i64,
    /// Encrypted with APP_KEY and never serialized; there is no reveal endpoint (#81 J6).
    #[serde(skip)]
    pub secret: LenientEncrypted<DomicilioSecret>,
    pub tenant_id: Option<String>,
    pub tested_at: Option<Timestamp>,
    pub test_ok: Option<bool>,
    pub set_by_id: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl DomicilioCredential {
    /// The secret for the API; the inner `Err` is the reason for the user.
    pub fn secret_for_api(&self) -> Result<&DomicilioSecret, &'static str> {
        match self.secret.read("domicilio_credentials", self.id) {
            Ok(Some(secret)) => Ok(secret),
            Ok(None) | Err(Unreadable) => Err(UNREADABLE_SECRET),
        }
    }

    pub async fn for_client(client_id: i64) -> laravel::Result<Option<DomicilioCredential>> {
        DomicilioCredential::query()
            .filter(DomicilioCredential::domicilio_client_id.eq(client_id))
            .first()
            .await
    }
}

/// What an opening returned: the tribunal's links to the full text (`ObterInteiroTeorModel`).
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize, db::Json)]
pub struct CommunicationContent {
    pub links: Vec<String>,
    pub additional_links: Vec<String>,
}

impl fmt::Debug for CommunicationContent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CommunicationContent([redacted])")
    }
}

const COMMUNICATIONS: &str = "domicilio_communications";

#[model]
pub struct DomicilioCommunication {
    pub id: i64,
    pub firm_id: i64,
    pub domicilio_client_id: i64,
    pub legal_case_id: Option<i64>,
    /// `numeroComunicacao`.
    pub source_id: String,
    /// `numeroProcesso` exactly as listed. Read it through [`DomicilioCommunication::process_number`].
    #[serde(skip)]
    pub source_process: LenientEncrypted<String>,
    /// Blind index of the CNJ number (`support::blind_index::cnj_index`), when `numeroProcesso` is a valid one.
    #[serde(skip)]
    pub case_number_index: Option<String>,
    /// `J.TR` from the CNJ number, for the court calendar.
    pub court_ref: Option<String>,
    pub court_name: Option<String>,
    pub court_unit: Option<String>,
    /// One of the `TYPE_*` constants.
    pub communication_type: String,
    pub intimation_kind: Option<String>,
    pub personal: Option<bool>,
    #[default]
    pub sealed_at_source: bool,
    /// `prazo` and `tipoPrazo` as sent by the court.
    pub term_length: Option<i32>,
    pub term_unit: Option<String>,
    /// `dataComunicacao`: the date the communication was sent to the Domicílio.
    pub sent_on: civil::Date,
    /// `dataFinalCiencia`.
    pub ciencia_due_on: Option<civil::Date>,
    /// One of the `STATUS_*` constants (raw portal value).
    pub portal_status: String,
    /// `dataCiente` (court-local date) when the portal reports ciência.
    pub portal_ciencia_on: Option<civil::Date>,
    #[default]
    pub portal_tacit: bool,
    pub opening_claimed_at: Option<Timestamp>,
    pub opened_at: Option<Timestamp>,
    pub opened_by_id: Option<i64>,
    #[default]
    #[serde(skip)]
    pub content: LenientEncrypted<CommunicationContent>,
    pub djen_publication_id: Option<i64>,
    #[default]
    pub outcome: String,
    pub deadline_id: Option<i64>,
    pub alert_kind: Option<String>,
    pub alert_raised_at: Option<Timestamp>,
    pub suggested_task_due_on: Option<civil::Date>,
    pub task_id: Option<i64>,
    pub last_seen_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl DomicilioCommunication {
    pub fn is_citation(&self) -> bool {
        self.communication_type == TYPE_CITATION
    }

    pub fn is_cancelled(&self) -> bool {
        self.portal_status == STATUS_CANCELLED
    }

    /// The process number as listed, or the fault that no key opens it.
    pub fn process_number(&self) -> Result<&str, Unreadable> {
        let process = self.source_process.read(COMMUNICATIONS, self.id)?;
        Ok(process.map(String::as_str).unwrap_or_default())
    }

    /// What the opening returned. `Err`: it is stored, and no key opens it.
    pub fn opened_content(&self) -> Result<Option<CommunicationContent>, Unreadable> {
        Ok(self.content.read(COMMUNICATIONS, self.id)?.cloned())
    }

    /// pt-BR name of the act, as used in the J3 confirmation text.
    pub fn type_label(&self) -> &'static str {
        type_label(&self.communication_type)
    }

    /// The firm's communications this user may know about: unlinked ones, and those of cases the user can see
    /// (sealed-case helpers, #28).
    pub fn visible_to(user_id: i64, firm_id: i64) -> Condition {
        DomicilioCommunication::firm_id.eq(firm_id)
            & (DomicilioCommunication::legal_case_id.is_null()
                | DomicilioCommunication::legal_case_id.is_in(LegalCase::visible_ids(user_id, firm_id)))
    }

    /// The communication if the user may know it exists, otherwise `404`.
    pub async fn find_visible(user_id: i64, firm_id: i64, id: i64) -> laravel::Result<DomicilioCommunication> {
        DomicilioCommunication::query()
            .filter(DomicilioCommunication::id.eq(id) & DomicilioCommunication::visible_to(user_id, firm_id))
            .first()
            .await?
            .ok_or_else(|| laravel::abort(404))
    }
}

pub fn type_label(communication_type: &str) -> &'static str {
    match communication_type {
        TYPE_CITATION => "citação",
        TYPE_INTIMATION => "intimação",
        TYPE_NOTIFICATION => "notificação",
        TYPE_VISTA => "vista",
        _ => "comunicação",
    }
}

/// J3's confirmation text, exactly as decided in #81 round 2.
pub fn confirmation_text(client: &DomicilioClient, communication: &DomicilioCommunication) -> String {
    format!(
        "Atenção: ao abrir o conteúdo desta {}, será registrada ciência oficial no Domicílio Judicial Eletrônico em \
         nome de {} usando seu CPF, iniciando o prazo processual. Confirma?",
        communication.type_label(),
        client.display_name()
    )
}

/// One "Abrir teor" (J3). Append-only: a trigger refuses UPDATE and DELETE outside a retention transaction.
#[model]
pub struct DomicilioOpening {
    pub id: i64,
    pub firm_id: i64,
    pub domicilio_client_id: i64,
    pub domicilio_communication_id: i64,
    /// `None` once the member was removed; `user_pseudonym` then identifies them (#81 I11, ADR 0019).
    pub user_id: Option<i64>,
    #[default]
    #[serde(skip)]
    pub cpf: LenientEncrypted<String>,
    pub user_pseudonym: Option<String>,
    pub client_cnpj: String,
    pub source_id: String,
    pub communication_type: String,
    pub opened_at_utc: Timestamp,
    /// The opening instant in the court's zone (CPC Art. 213 p.u.; #103 G1), RFC 3339 with offset.
    pub court_local_at: String,
    pub court_time_zone: String,
    pub court_local_date: civil::Date,
    pub http_status: Option<i32>,
    /// `opened`, `already_opened` (HTTP 422: ciência taken elsewhere) or `failed`.
    pub result: String,
    pub confirmation_text: String,
}

pub const OPENING_OPENED: &str = "opened";
pub const OPENING_ALREADY_OPENED: &str = "already_opened";
pub const OPENING_FAILED: &str = "failed";

impl DomicilioOpening {
    pub async fn record(new: NewOpening<'_>) -> laravel::Result<DomicilioOpening> {
        create!(DomicilioOpening {
            firm_id: new.client.firm_id,
            domicilio_client_id: new.client.id,
            domicilio_communication_id: new.communication.id,
            user_id: Some(new.user_id),
            cpf: Some(new.cpf.to_string()),
            client_cnpj: new.client.cnpj.clone(),
            source_id: new.communication.source_id.clone(),
            communication_type: new.communication.communication_type.clone(),
            opened_at_utc: new.opened_at,
            court_local_at: new.court_local_at,
            court_time_zone: new.court_time_zone,
            court_local_date: new.court_local_date,
            http_status: new.http_status.map(i32::from),
            result: new.result.to_string(),
            confirmation_text: new.confirmation_text,
        })
        .await
    }
}

pub struct NewOpening<'a> {
    pub client: &'a DomicilioClient,
    pub communication: &'a DomicilioCommunication,
    pub user_id: i64,
    pub cpf: &'a str,
    pub opened_at: Timestamp,
    pub court_local_at: String,
    pub court_time_zone: String,
    pub court_local_date: civil::Date,
    pub http_status: Option<u16>,
    pub result: &'static str,
    pub confirmation_text: String,
}

pub struct DomicilioPolicy;

#[policy]
impl DomicilioPolicy {
    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        has(user, firm_id, VIEW_PERMISSION).await
    }

    /// Client companies, the J1 checklist, representatives, credentials and monitoring.
    pub async fn manage(user: &User, firm_id: i64) -> bool {
        has(user, firm_id, MANAGE_PERMISSION).await
    }

    pub async fn view(user: &User, communication: &DomicilioCommunication) -> bool {
        has(user, communication.firm_id, VIEW_PERMISSION).await && case_visible(user, communication).await
    }

    /// Linking a case and the J4 task: also needs to see the communication.
    pub async fn work(user: &User, communication: &DomicilioCommunication) -> bool {
        has(user, communication.firm_id, VIEW_PERMISSION).await
            && has(user, communication.firm_id, "law.cases.manage").await
            && case_visible(user, communication).await
    }

    /// "Abrir teor" (J3). The handler also requires the user to be a registered representative of the company.
    pub async fn open(user: &User, communication: &DomicilioCommunication) -> bool {
        has(user, communication.firm_id, VIEW_PERMISSION).await
            && has(user, communication.firm_id, OPEN_PERMISSION).await
            && case_visible(user, communication).await
    }
}

async fn has(user: &User, firm_id: i64, permission: &str) -> bool {
    FirmUser::user_has_permission(user.id, firm_id, permission)
        .await
        .unwrap_or(false)
}

async fn case_visible(user: &User, communication: &DomicilioCommunication) -> bool {
    LegalCase::can_view_id(user.id, communication.firm_id, communication.legal_case_id)
        .await
        .unwrap_or(false)
}

#[factory(DomicilioClient)]
pub struct DomicilioClientFactory;

impl DomicilioClientFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<DomicilioClient> {
        create!(DomicilioClient {
            firm_id: 1,
            contact_id: 1,
            cnpj: "11222333000181",
            legal_name: format!("{} Ltda.", fake.word()),
        })
    }
}

#[factory(DomicilioCommunication)]
pub struct DomicilioCommunicationFactory;

impl DomicilioCommunicationFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<DomicilioCommunication> {
        create!(DomicilioCommunication {
            firm_id: 1,
            domicilio_client_id: 1,
            source_id: format!("{}-{}", fake.word(), fake.word()),
            source_process: "00012345620268260100".to_string(),
            communication_type: TYPE_INTIMATION,
            sent_on: laravel::time::today(),
            portal_status: STATUS_IN_PROGRESS,
            last_seen_at: laravel::now().timestamp(),
        })
    }
}
