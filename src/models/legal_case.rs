use std::fmt;

use laravel::auth::policy;
use laravel::crypt::Encrypted;
use laravel::db::{self, Builder, Condition};
use laravel::model::{Faker, IntoCreate, create, factory, model, update};
use laravel::time::{Timestamp, civil};
use serde::{Deserialize, Serialize};

use crate::models::{
    BreakGlassRequest, CONFIDENTIAL_VIEW_ALL_PERMISSION, CaseMember, FirmUser, LEVEL_CONFIDENCIAL, LEVEL_NORMAL,
    LEVEL_SIGILOSO, Permission, ProfilePermission, User,
};
use crate::support::blind_index::cnj_index;
use crate::support::cnj::CnjNumber;

/// A judicial or extrajudicial matter (processo). See `docs/domain/cases.md`.
#[model]
pub struct LegalCase {
    pub id: i64,
    pub firm_id: i64,
    pub contact_id: Option<i64>,
    pub responsible_user_id: Option<i64>,
    /// CNJ unique number, stored masked (`NNNNNNN-DD.AAAA.J.TR.OOOO`, Res. CNJ 65/2008).
    pub case_number: Option<String>,
    pub title: String,
    pub practice_area: Option<String>,
    pub court: Option<String>,
    /// Segredo de justiça (Art. 189 CPC, #28). See `docs/domain/sealed-cases.md` and ADR 0014.
    #[default]
    pub is_sealed: bool,
    /// Confidentiality level (`normal`, `confidencial`, `sigiloso`). `is_sealed = true` always wins.
    #[default]
    pub confidentiality_level: String,
    /// Sigilo estrito (#99, ADR 0017): only the allow-list sees this sealed case, partners included. Always
    /// `false` while the case is not sealed (a CHECK constraint enforces it; [`LegalCase::write_text`] clears it).
    #[default]
    pub strict_seal: bool,
    /// Lifting the secrecy (#105, #81 F6): the date of the court's decision. Recorded while the case is still
    /// sealed; the case is released to the firm only after an explicit confirmation (`law::case_releases`).
    pub secrecy_lifted_on: Option<civil::Date>,
    /// User who recorded the secrecy-lifting decision (#75 SoD).
    pub secrecy_lifted_by_user_id: Option<i64>,
    /// The decision that lifted the secrecy, encrypted with `APP_KEY` (entered while the case is sealed; it stays
    /// encrypted after the release). Never logged.
    #[serde(skip)]
    pub secrecy_lift_decision: Option<Encrypted<String>>,
    /// One of [`CASE_STATUSES`]. Kept as text so other modules' factories stay source compatible.
    pub status: String,
    pub contracted_fee_cents: Option<i64>,
    #[default]
    pub currency: String,
    /// One of [`CASE_TYPES`].
    #[default]
    pub case_type: String,
    pub court_unit: Option<String>,
    pub district: Option<String>,
    pub state: Option<String>,
    pub instance: Option<String>,
    pub phase: Option<String>,
    pub subject: Option<String>,
    pub opposing_party: Option<String>,
    pub cause_value_cents: Option<i64>,
    pub opened_on: Option<civil::Date>,
    pub closed_on: Option<civil::Date>,
    pub description: Option<String>,
    /// The real [`CaseText`] of a sealed case, encrypted with `APP_KEY`. The plain columns then hold
    /// [`SEALED_TITLE`] and `NULL`s. Read text through [`LegalCase::text`], never the columns.
    #[serde(skip)]
    pub sealed_text: Option<Encrypted<CaseText>>,
    /// Blind index of the CNJ number (`support::blind_index::cnj_index`), set for every numbered case.
    #[serde(skip)]
    pub case_number_index: Option<String>,
    // Statutory stall periods (#106): see `services::stall_periods` and `docs/domain/stagnation-alerts.md` §9.
    /// One of `services::stall_periods::ENFORCEMENT_KINDS`, or `None` when the case is not an enforcement.
    pub enforcement_kind: Option<String>,
    /// "Ciência da primeira tentativa infrutífera" (CPC Art. 921 §4º; Lei 6.830/1980 Art. 40).
    pub unsuccessful_attempt_known_on: Option<civil::Date>,
    /// Substantive prescription period in years, as given by the lawyer.
    pub prescription_years: Option<i32>,
    /// An act or diligence pending on the plaintiff client since this date (CPC Art. 485 III).
    pub plaintiff_pending_since: Option<civil::Date>,
    #[default]
    pub portal_enabled: bool,
    #[serde(skip)]
    pub portal_status_summary_encrypted: Option<Encrypted<String>>,
    /// Outcome from the client's side (#71, ADR 0071): one of [`OUTCOMES`], or `None` while undecided.
    pub outcome: Option<String>,
    pub outcome_at: Option<civil::Date>,
    pub outcome_amount_cents: Option<i64>,
    /// Stale-tab guard for the outcome form; bumped on every outcome write.
    #[default]
    pub revision: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Neutral title stored in the plain `title` column of a sealed case, so a query that forgets the
/// visibility helper shows this rather than the real title.
pub const SEALED_TITLE: &str = "Processo sigiloso";

/// Manage the allow-list and the sealed flag of cases (#28).
pub const SEALED_MANAGE_PERMISSION: &str = "law.cases.sealed.manage";

/// Firm owners and administrators see every case of the firm, strict ones included (owner decision, ADR 0017).
/// Their views of sealed cases are logged like anyone else's.
pub const ALL_CASES_PERMISSION: &str = "law.cases.all.view";

/// Register and answer data subjects' erasure requests on case data (LGPD, #105).
pub const ERASURE_REQUESTS_PERMISSION: &str = "law.erasure_requests.manage";

/// The free-text fields of a case that are encrypted at rest when it is sealed (ADR 0014).
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize, db::Json)]
pub struct CaseText {
    pub title: String,
    pub case_number: Option<String>,
    pub subject: Option<String>,
    pub opposing_party: Option<String>,
    pub description: Option<String>,
}

impl fmt::Debug for CaseText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CaseText([redacted])")
    }
}

/// Column values for writing a [`CaseText`]: plain for an ordinary case, placeholder plus ciphertext when sealed.
pub struct StoredText {
    pub title: String,
    pub case_number: Option<String>,
    pub subject: Option<String>,
    pub opposing_party: Option<String>,
    pub description: Option<String>,
    pub sealed_text: Option<CaseText>,
    pub case_number_index: Option<String>,
}

impl CaseText {
    pub fn stored(self, firm_id: i64, sealed: bool) -> laravel::Result<StoredText> {
        let case_number_index = match self.case_number.as_deref().map(CnjNumber::parse) {
            Some(Ok(number)) => Some(cnj_index(firm_id, &number)?),
            _ => None,
        };

        if !sealed {
            return Ok(StoredText {
                title: self.title,
                case_number: self.case_number,
                subject: self.subject,
                opposing_party: self.opposing_party,
                description: self.description,
                sealed_text: None,
                case_number_index,
            });
        }

        Ok(StoredText {
            title: SEALED_TITLE.to_string(),
            case_number: None,
            subject: None,
            opposing_party: None,
            description: None,
            sealed_text: Some(self),
            case_number_index,
        })
    }
}

pub const CASE_TYPE_JUDICIAL: &str = "judicial";
pub const CASE_TYPE_EXTRAJUDICIAL: &str = "extrajudicial";
pub const CASE_TYPES: &[&str] = &[CASE_TYPE_JUDICIAL, CASE_TYPE_EXTRAJUDICIAL];

/// No hard delete: a case leaves the active list by moving to `closed` or `archived`.
pub const CASE_STATUSES: &[&str] = &["active", "suspended", "closed", "archived"];

/// Case outcomes, from the firm's client's side (#71, ADR 0071).
pub const OUTCOMES: &[&str] = &[
    "procedente",
    "parcialmente_procedente",
    "improcedente",
    "acordo",
    "desistencia",
    "extinto_sem_merito",
    "outro",
];

/// Instância: first instance, second instance (tribunais locais/regionais), superior courts.
pub const CASE_INSTANCES: &[&str] = &["first", "second", "superior"];

/// Fase processual.
pub const CASE_PHASES: &[&str] = &["knowledge", "appeal", "enforcement", "closed"];

/// Federative units (UF).
pub const BRAZILIAN_STATES: &[&str] = &[
    "AC", "AL", "AP", "AM", "BA", "CE", "DF", "ES", "GO", "MA", "MT", "MS", "MG", "PA", "PB", "PR", "PE", "PI", "RJ",
    "RN", "RS", "RO", "RR", "SC", "SP", "SE", "TO",
];

impl LegalCase {
    pub fn is_judicial(&self) -> bool {
        self.case_type == CASE_TYPE_JUDICIAL
    }

    pub fn effective_confidentiality_level(&self) -> &str {
        if self.is_sealed {
            LEVEL_SIGILOSO
        } else {
            &self.confidentiality_level
        }
    }

    /// The case's real free text: decrypted for a sealed case, the plain columns otherwise.
    /// Only call it on a case the user may see (see [`LegalCase::visible_to`]).
    pub fn text(&self) -> CaseText {
        if self.is_sealed
            && let Some(sealed) = &self.sealed_text
        {
            return (**sealed).clone();
        }

        CaseText {
            title: self.title.clone(),
            case_number: self.case_number.clone(),
            subject: self.subject.clone(),
            opposing_party: self.opposing_party.clone(),
            description: self.description.clone(),
        }
    }
}

/// # Sealed-case visibility: the one helper every case-linked query goes through (#28, #99)
///
/// A case the user can see is in the current firm and either not sealed, or sealed with the user on its
/// `case_members` allow-list (Art. 189 §1 CPC), or sealed **without strict secrecy** with the user holding
/// `law.cases.sealed.manage` as an active member (the partners), or the user holds `law.cases.all.view` (firm owners
/// and administrators, who see every case). A strict case (`strict_seal`, ADR 0017; the default once a case is
/// sealed) is visible to its allow-list and to `law.cases.all.view` holders only. Permissions (`law.cases.view`, ...) stay in the policies;
/// these functions only answer "may this user know the case exists?". Anything else must look like a 404.
///
/// ```ignore
/// // Listing cases:
/// LegalCase::query().filter(LegalCase::visible_to(user.id, firm_id))
/// // Listing records linked to a case (Deadline, Task, Hearing, Publication...):
/// Deadline::query().filter(Deadline::legal_case_id.is_in(LegalCase::visible_ids(user.id, firm_id)))
/// // Loading one case from a route or form field (404 otherwise):
/// let legal_case = LegalCase::find_visible(user.id, firm_id, case_id).await?;
/// // Checking an optional link: `LegalCase::can_view_id(user.id, firm_id, legal_case_id).await?`
/// ```
impl LegalCase {
    /// Condition for `LegalCase` queries: the firm's cases this user may see.
    pub fn visible_to(user_id: i64, firm_id: i64) -> Condition {
        let allowed = CaseMember::query()
            .filter(CaseMember::firm_id.eq(firm_id) & CaseMember::user_id.eq(user_id))
            .select_column(CaseMember::legal_case_id);
        let break_glass_allowed = BreakGlassRequest::query()
            .filter(
                BreakGlassRequest::firm_id.eq(firm_id)
                    & BreakGlassRequest::requester_user_id.eq(user_id)
                    & BreakGlassRequest::status.eq("approved")
                    & BreakGlassRequest::expires_at.is_not_null()
                    & BreakGlassRequest::expires_at.gt(laravel::now().timestamp()),
            )
            .select_column(BreakGlassRequest::legal_case_id);

        let unsealed_visible = LegalCase::is_sealed.eq(false)
            & (LegalCase::confidentiality_level.eq(LEVEL_NORMAL)
                | (LegalCase::confidentiality_level.eq(LEVEL_CONFIDENCIAL)
                    & (LegalCase::responsible_user_id.eq(user_id)
                        | LegalCase::id.is_in(allowed.clone())
                        | LegalCase::id.is_in(break_glass_allowed)
                        | LegalCase::firm_id.is_in(firms_with_permission(
                            user_id,
                            firm_id,
                            CONFIDENTIAL_VIEW_ALL_PERMISSION,
                        ))
                        | LegalCase::firm_id.is_in(firms_with_permission(user_id, firm_id, ALL_CASES_PERMISSION)))));

        let sealed_visible = LegalCase::is_sealed.eq(true)
            & (LegalCase::id.is_in(allowed)
                | LegalCase::firm_id.is_in(firms_with_permission(user_id, firm_id, ALL_CASES_PERMISSION))
                | (LegalCase::strict_seal.eq(false)
                    & LegalCase::firm_id.is_in(firms_with_permission(user_id, firm_id, SEALED_MANAGE_PERMISSION))));

        LegalCase::firm_id.eq(firm_id) & (unsealed_visible | sealed_visible)
    }

    /// Visibility for disclosing case details where the caller has not separately checked the Law policy.
    pub(crate) fn disclosure_visibility(user_id: i64, firm_id: i64) -> Condition {
        Self::visible_to(user_id, firm_id)
            & Self::firm_id.is_in(firms_with_permission(user_id, firm_id, "law.cases.view"))
    }

    /// Subquery of the IDs of [`LegalCase::visible_to`], for `<linked>::legal_case_id.is_in(...)`.
    pub fn visible_ids(user_id: i64, firm_id: i64) -> Builder {
        LegalCase::query()
            .filter(LegalCase::visible_to(user_id, firm_id))
            .select_column(LegalCase::id)
    }

    /// The case if this user may see it, otherwise `404` (also for other firms' and missing cases).
    pub async fn find_visible(user_id: i64, firm_id: i64, case_id: i64) -> laravel::Result<LegalCase> {
        LegalCase::query()
            .filter(LegalCase::id.eq(case_id) & LegalCase::visible_to(user_id, firm_id))
            .first()
            .await?
            .ok_or_else(|| laravel::abort(404))
    }

    /// Whether this user may see the case with this ID in the firm. `None` (no linked case) is visible.
    pub async fn can_view_id(user_id: i64, firm_id: i64, case_id: Option<i64>) -> laravel::Result<bool> {
        let Some(case_id) = case_id else {
            return Ok(true);
        };
        LegalCase::query()
            .filter(LegalCase::id.eq(case_id) & LegalCase::visible_to(user_id, firm_id))
            .exists()
            .await
    }

    /// Whether this user may see an already loaded case. Same rule as [`LegalCase::visible_to`] (one source of
    /// truth: it asks the database with it), so strict secrecy (#99) applies here too.
    pub async fn can_view(user_id: i64, legal_case: &LegalCase) -> laravel::Result<bool> {
        if !legal_case.is_sealed && legal_case.confidentiality_level == LEVEL_NORMAL {
            return Ok(true);
        }
        Self::can_view_id(user_id, legal_case.firm_id, Some(legal_case.id)).await
    }

    /// The visible case with this CNJ number, matching the plain column or the blind index (sealed cases).
    pub async fn find_visible_by_cnj(
        user_id: i64,
        firm_id: i64,
        number: &CnjNumber,
    ) -> laravel::Result<Option<LegalCase>> {
        LegalCase::query()
            .filter(LegalCase::visible_to(user_id, firm_id) & LegalCase::cnj_condition(firm_id, number)?)
            .first()
            .await
    }

    /// Matches a CNJ number on the plain column or on the blind index, without any visibility check.
    /// For system jobs (e.g. publication matching, #27) that must then apply [`LegalCase::visible_to`] per user.
    pub fn cnj_condition(firm_id: i64, number: &CnjNumber) -> laravel::Result<Condition> {
        Ok(
            LegalCase::case_number.eq(number.to_string())
                | LegalCase::case_number_index.eq(cnj_index(firm_id, number)?),
        )
    }
}

/// Used with `law.cases.sealed.manage` (the partners, who see every non-strict sealed case: owner decision
/// 2026-12-03; EOAB Arts. 15-17 and the Código de Ética) and with `law.cases.all.view` (owners and administrators,
/// who see every case: owner decision 2026-12-03, ADR 0017).
///
/// The firm (as a one-row subquery) if this user's active profile there holds `permission`, otherwise no rows.
fn firms_with_permission(user_id: i64, firm_id: i64, permission: &'static str) -> Builder {
    let permission_ids = Permission::query()
        .filter(Permission::key.eq(permission))
        .select_column(Permission::id);
    let profile_ids = ProfilePermission::query()
        .filter(ProfilePermission::permission_id.is_in(permission_ids))
        .select_column(ProfilePermission::profile_id);
    FirmUser::query()
        .filter(
            FirmUser::user_id.eq(user_id)
                & FirmUser::firm_id.eq(firm_id)
                & FirmUser::active.eq(true)
                & FirmUser::profile_id.is_in(profile_ids),
        )
        .select_column(FirmUser::firm_id)
}

/// Writing sealed state. Callers log `legal_case.sealed` / `legal_case.unsealed` themselves.
impl LegalCase {
    /// Stores `text` (and `is_sealed`) through [`CaseText::stored`]: plain columns, or placeholder plus ciphertext.
    pub async fn write_text(&mut self, text: CaseText, sealed: bool) -> laravel::Result<()> {
        let was_sealed = self.is_sealed;
        let stored = text.stored(self.firm_id, sealed)?;
        // Sealing a case makes it strict by default (owner decision, ADR 0017); a partner or the responsible
        // lawyer may relax it afterwards. Unsealing turns strict secrecy off (#99); callers log
        // `legal_case.strict_seal_disabled`.
        let strict_seal = sealed && (self.strict_seal || !was_sealed);
        let portal_enabled = !sealed && self.portal_enabled;
        let portal_status_summary_encrypted = if sealed {
            None
        } else {
            self.portal_status_summary_encrypted.clone()
        };
        let confidentiality_level = if sealed {
            LEVEL_SIGILOSO.to_string()
        } else if was_sealed {
            LEVEL_NORMAL.to_string()
        } else {
            self.confidentiality_level.clone()
        };
        Box::pin(db::transaction(async |_| {
            if sealed {
                db::query!(
                    "UPDATE legal_cases SET portal_enabled = false, portal_status_summary_encrypted = NULL
                     WHERE firm_id = {self.firm_id} AND id = {self.id} AND portal_enabled = true"
                )
                .update()
                .await?;
            }
            update!(self {
                is_sealed: sealed,
                confidentiality_level: confidentiality_level,
                strict_seal: strict_seal,
                portal_enabled: portal_enabled,
                portal_status_summary_encrypted: portal_status_summary_encrypted,
                title: stored.title,
                case_number: stored.case_number,
                subject: stored.subject,
                opposing_party: stored.opposing_party,
                description: stored.description,
                sealed_text: stored.sealed_text,
                case_number_index: stored.case_number_index,
            })
            .await?;
            // The case's publications follow it: encrypted while sealed, re-encrypted on key rotation, restored on
            // unsealing (#28 with #27). Edits of a case that is and stays unsealed leave them alone.
            // Sealing again starts a new secrecy: a previous lifting no longer applies (#105).
            if sealed && !was_sealed && self.secrecy_lifted_on.is_some() {
                update!(self {
                    secrecy_lifted_on: None::<civil::Date>,
                    secrecy_lifted_by_user_id: None::<i64>,
                    secrecy_lift_decision: None::<String>,
                })
                .await?;
            }
            if sealed || was_sealed {
                Box::pin(crate::models::Publication::reseal_for_case(
                    self.firm_id,
                    self.id,
                    sealed,
                ))
                .await?;
                // Filing proofs of its deadlines follow it too (#29, ADR 0015).
                Box::pin(crate::models::FilingProof::reseal_for_case(
                    self.firm_id,
                    self.id,
                    sealed,
                ))
                .await?;
                if sealed {
                    Box::pin(crate::services::rag::purge_case(self.firm_id, self.id)).await?;
                    Box::pin(crate::services::agent_runtime::scrub_runs_for_case(
                        self.firm_id,
                        self.id,
                        "[sigiloso]",
                    ))
                    .await?;
                    Box::pin(crate::services::document_validation::scrub_for_case(
                        self.firm_id,
                        self.id,
                        "[sigiloso]",
                    ))
                    .await?;
                    Box::pin(crate::services::portal::disable_for_sealed_case(self.firm_id, self.id)).await?;
                }
            }
            Ok(())
        }))
        .await?;
        if !sealed {
            let _ = laravel::queue::dispatch(crate::jobs::IndexRagSource {
                firm_id: self.firm_id,
                source_type: crate::models::rag_chunk::SOURCE_LEGAL_CASE.to_string(),
                source_id: self.id,
            })
            .await;
        }
        Ok(())
    }

    /// Seals the case: encrypts its text and puts the actor and the responsible lawyer on the allow-list.
    pub async fn seal(&mut self, actor_id: i64) -> laravel::Result<()> {
        let text = self.text();
        self.write_text(text, true).await?;
        self.add_initial_members(actor_id).await
    }

    /// Puts whoever sealed the case and its responsible lawyer on the allow-list (#28).
    pub async fn add_initial_members(&self, actor_id: i64) -> laravel::Result<()> {
        CaseMember::add(self.firm_id, self.id, actor_id, Some(actor_id)).await?;
        if let Some(responsible) = self.responsible_user_id {
            CaseMember::add(self.firm_id, self.id, responsible, Some(actor_id)).await?;
        }
        Ok(())
    }

    /// Unseals the case: the text goes back to the plain columns. The allow-list rows are kept (unused while
    /// unsealed) so sealing again restores the same members; see `docs/domain/sealed-cases.md`.
    pub async fn unseal(&mut self) -> laravel::Result<()> {
        let text = self.text();
        self.write_text(text, false).await
    }
}

pub struct LegalCasePolicy;

#[policy]
impl LegalCasePolicy {
    /// Listing a firm's cases needs `law.cases.view` (which implies an active membership).
    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        Self::has(user, firm_id, "law.cases.view").await
    }

    pub async fn view(user: &User, legal_case: &LegalCase) -> bool {
        Self::has(user, legal_case.firm_id, "law.cases.view").await
            && LegalCase::can_view(user.id, legal_case).await.unwrap_or(false)
    }

    pub async fn create(user: &User, firm_id: i64) -> bool {
        Self::has(user, firm_id, "law.cases.manage").await
    }

    pub async fn update(user: &User, legal_case: &LegalCase) -> bool {
        Self::has(user, legal_case.firm_id, "law.cases.manage").await
            && LegalCase::can_view(user.id, legal_case).await.unwrap_or(false)
    }

    /// Sealing, unsealing and editing the allow-list (`law.cases.sealed.manage`). Firm-level check; handlers
    /// load the case with [`LegalCase::find_visible`] first, so a non-member gets 404.
    pub async fn manage_sealed(user: &User, firm_id: i64) -> bool {
        Self::has(user, firm_id, SEALED_MANAGE_PERMISSION).await
    }

    /// Turning strict secrecy on or off (#99, ADR 0017): a sealed case whose allow-list holds the user, who is a
    /// partner (`law.cases.sealed.manage`) or the case's responsible lawyer. Requiring the allow-list means nobody
    /// can lock themselves out, and a partner who only sees the case through the partner exception can't use it.
    pub async fn manage_strict_seal(user: &User, legal_case: &LegalCase) -> bool {
        legal_case.is_sealed
            && Self::has(user, legal_case.firm_id, "law.cases.view").await
            && (Self::has(user, legal_case.firm_id, ALL_CASES_PERMISSION).await
                || (CaseMember::is_member(legal_case.id, user.id).await.unwrap_or(false)
                    && (legal_case.responsible_user_id == Some(user.id)
                        || Self::has(user, legal_case.firm_id, SEALED_MANAGE_PERMISSION).await)))
    }

    // Lifting the secrecy and the LGPD erasure requests (#105).
    /// Recording the lifting of a sealed case's secrecy and releasing it to the firm (#81 F6): editing the case
    /// (`law.cases.manage`) and managing sealed cases (`law.cases.sealed.manage`), on a case the user may see.
    pub async fn lift_secrecy(user: &User, legal_case: &LegalCase) -> bool {
        legal_case.is_sealed
            && Self::has(user, legal_case.firm_id, SEALED_MANAGE_PERMISSION).await
            && Self::update(user, legal_case).await
    }

    /// Registering a data subject's erasure request on the case (`law.erasure_requests.manage`).
    pub async fn handle_erasure_request(user: &User, legal_case: &LegalCase) -> bool {
        Self::has(user, legal_case.firm_id, ERASURE_REQUESTS_PERMISSION).await && Self::view(user, legal_case).await
    }
}

impl LegalCasePolicy {
    async fn has(user: &User, firm_id: i64, permission: &str) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, permission)
            .await
            .unwrap_or(false)
    }
}

#[factory(LegalCase)]
pub struct LegalCaseFactory;

impl LegalCaseFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<LegalCase> {
        create!(LegalCase {
            firm_id: 1,
            title: format!("Ação {}", fake.word()),
            status: "active",
        })
    }

    pub fn extrajudicial(self) -> Self {
        self.state(|legal_case, _| {
            legal_case
                .case_type(CASE_TYPE_EXTRAJUDICIAL)
                .subject("Consultoria contratual")
        })
    }
}
