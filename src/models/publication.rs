use laravel::auth::policy;
use laravel::db;
use laravel::model::{Faker, IntoCreate, create, factory, model, update};
use laravel::time::{Timestamp, civil};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::models::{FirmUser, LegalCase, User, rag_chunk};
use crate::support::lenient_encrypted::{LenientEncrypted, Unreadable};

const PUBLICATIONS: &str = "publications";

/// A court communication captured for one firm (`docs/domain/publications.md`, ADR 0013).
#[model]
pub struct Publication {
    pub id: i64,
    pub firm_id: i64,
    /// `djen` or `fake`; later other sources behind the same trait.
    pub source: String,
    /// The source's stable id (DJEN `id`). Unique per firm and source: re-imports are idempotent.
    pub source_id: String,
    pub source_hash: Option<String>,
    pub source_url: Option<String>,
    pub tribunal: String,
    pub court_unit: Option<String>,
    pub court_unit_source_id: Option<String>,
    /// Masked CNJ number (Res. CNJ 65/2008).
    pub case_number: Option<String>,
    pub communication_type: Option<String>,
    pub document_type: Option<String>,
    pub procedural_class: Option<String>,
    pub medium: Option<String>,
    /// Data de disponibilização: the only date the source gives.
    pub availability_date: civil::Date,
    /// Data de publicação, computed by the deadline engine (CPC Art. 224 §2º; Lei 11.419/2006 Art. 4º §3º).
    pub publication_date: Option<civil::Date>,
    pub publication_rule_version: Option<String>,
    /// Tribunal HTML, verbatim. Never logged, never rendered as HTML. Empty while the publication is linked to a
    /// sealed case: read it through [`Publication::content`].
    #[serde(skip)]
    pub raw_text: String,
    #[serde(skip)]
    pub raw_payload: serde_json::Value,
    pub content_sha256: String,
    /// Text, payload and CNJ number, encrypted (APP_KEY) while the linked case is sealed (#28, Art. 189 CPC).
    #[default]
    #[serde(skip)]
    pub sealed_content: LenientEncrypted<PublicationContent>,
    #[default]
    pub source_active: bool,
    pub cancelled_on: Option<civil::Date>,
    pub cancellation_reason: Option<String>,
    pub legal_case_id: Option<i64>,
    /// One of [`MATCH_REASONS`].
    pub match_reason: Option<String>,
    pub matched_by_user_id: Option<i64>,
    /// Member whose OAB registration matched, suggested as responsible.
    pub suggested_user_id: Option<i64>,
    /// One of [`PUBLICATION_STATUSES`].
    pub status: String,
    pub dismissed_reason: Option<String>,
    /// First time a member opened it; `null` means "nova".
    pub seen_at: Option<Timestamp>,
    pub first_seen_at: Timestamp,
    pub last_seen_at: Timestamp,
    /// The text was scrubbed by the retention job, 5 years after the case's final archiving (#105, ADR 0019).
    pub content_purged_at: Option<Timestamp>,
    #[default]
    pub portal_visible: bool,
    #[default]
    #[serde(skip)]
    pub portal_summary_encrypted: LenientEncrypted<String>,
    #[default]
    #[serde(skip)]
    pub portal_summary_draft_encrypted: LenientEncrypted<String>,
    pub portal_summary_approved_by_id: Option<i64>,
    pub portal_summary_approved_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Linked to a firm case (by CNJ number or by hand).
pub const STATUS_MATCHED: &str = "matched";
/// Kept because a member's OAB pair is a recipient, but no firm case has its CNJ number.
pub const STATUS_UNMATCHED: &str = "unmatched";
pub const STATUS_DISMISSED: &str = "dismissed";
/// A deadline was created from it.
pub const STATUS_PROCESSED: &str = "processed";
pub const PUBLICATION_STATUSES: &[&str] = &[STATUS_MATCHED, STATUS_UNMATCHED, STATUS_DISMISSED, STATUS_PROCESSED];
/// Statuses still waiting for triage.
pub const PENDING_STATUSES: &[&str] = &[STATUS_MATCHED, STATUS_UNMATCHED];

pub const MATCH_CNJ_NUMBER: &str = "cnj_number";
pub const MATCH_OAB: &str = "oab";
pub const MATCH_MANUAL: &str = "manual";
pub const MATCH_REASONS: &[&str] = &[MATCH_CNJ_NUMBER, MATCH_OAB, MATCH_MANUAL];

impl Publication {
    pub fn is_cancelled(&self) -> bool {
        !self.source_active || self.cancelled_on.is_some()
    }

    pub fn is_pending(&self) -> bool {
        PENDING_STATUSES.contains(&self.status.as_str())
    }

    /// "Nova": waiting for triage and never opened.
    pub fn is_new(&self) -> bool {
        self.seen_at.is_none() && self.is_pending()
    }
}

/// What a sealed case's publication hides: the text, the source payload, the CNJ number, and the source's link and
/// certificate hash (both can lead back to the case or the document).
#[derive(Clone, Default, PartialEq, Serialize, Deserialize, db::Json)]
pub struct PublicationContent {
    pub raw_text: String,
    pub raw_payload: serde_json::Value,
    pub case_number: Option<String>,
    #[serde(default)]
    pub source_url: Option<String>,
    #[serde(default)]
    pub source_hash: Option<String>,
}

impl PublicationContent {
    /// The plain-column values stored for `self`: itself when not sealed, empty placeholders when sealed.
    pub fn stored(self, sealed: bool) -> (PublicationContent, Option<PublicationContent>) {
        if sealed {
            let placeholder = PublicationContent {
                raw_payload: json!({}),
                ..PublicationContent::default()
            };
            (placeholder, Some(self))
        } else {
            (self, None)
        }
    }
}

impl std::fmt::Debug for PublicationContent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PublicationContent([redacted])")
    }
}

/// A revision's payload, encrypted while the publication's case is sealed.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize, db::Json)]
pub struct SealedPayload(pub serde_json::Value);

impl std::fmt::Debug for SealedPayload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SealedPayload([redacted])")
    }
}

/// Sealed-case encryption for publications (#28 with #27). The only way to read or write their content.
impl Publication {
    /// The real content, decrypted when sealed, or the fault that no key opens it.
    pub fn content(&self) -> Result<PublicationContent, Unreadable> {
        if let Some(sealed) = self.sealed_content.read(PUBLICATIONS, self.id)? {
            return Ok(sealed.clone());
        }
        Ok(PublicationContent {
            raw_text: self.raw_text.clone(),
            raw_payload: self.raw_payload.clone(),
            case_number: self.case_number.clone(),
            source_url: self.source_url.clone(),
            source_hash: self.source_hash.clone(),
        })
    }

    /// The CNJ number, decrypted when sealed (cheaper than [`Publication::content`] for lists).
    pub fn real_case_number(&self) -> Result<Option<String>, Unreadable> {
        let sealed = self.sealed_content.read(PUBLICATIONS, self.id)?;
        Ok(sealed.map_or_else(|| self.case_number.clone(), |sealed| sealed.case_number.clone()))
    }

    /// Stores `content` in the plain columns, or encrypted with empty placeholders when `sealed`.
    pub async fn write_content(&mut self, content: PublicationContent, sealed: bool) -> laravel::Result<()> {
        let (plain, sealed_content) = content.stored(sealed);
        update!(self {
            raw_text: plain.raw_text,
            raw_payload: plain.raw_payload,
            case_number: plain.case_number,
            source_url: plain.source_url,
            source_hash: plain.source_hash,
            sealed_content: sealed_content,
        })
        .await
    }

    /// Whether the firm case with this id is sealed, so a new row can be written encrypted from the start.
    pub async fn case_is_sealed(firm_id: i64, case_id: Option<i64>) -> laravel::Result<bool> {
        let Some(case_id) = case_id else {
            return Ok(false);
        };
        Ok(LegalCase::query()
            .filter(LegalCase::id.eq(case_id) & LegalCase::firm_id.eq(firm_id))
            .first()
            .await?
            .is_some_and(|c| c.is_sealed))
    }

    /// Encrypts or decrypts this publication (and its revisions) to match its linked case's sealing. Call it
    /// after the content or the link changes. What no key opens stays encrypted as it is (#519).
    pub async fn sync_sealing(&mut self) -> laravel::Result<()> {
        let sealed = Self::case_is_sealed(self.firm_id, self.legal_case_id).await?;
        if sealed != self.sealed_content.is_some()
            && let Ok(content) = self.content()
        {
            self.write_content(content, sealed).await?;
        }
        if sealed {
            rag_chunk::purge_source(self.firm_id, rag_chunk::SOURCE_PUBLICATION, self.id).await?;
        }
        PublicationRevision::sync_sealing(self.firm_id, self.id, sealed).await
    }

    /// Re-encrypts (or decrypts) every publication of a case after it is sealed, unsealed or its key rotated.
    pub async fn reseal_for_case(firm_id: i64, case_id: i64, sealed: bool) -> laravel::Result<()> {
        let publications = Publication::query()
            .filter(Publication::firm_id.eq(firm_id) & Publication::legal_case_id.eq(case_id))
            .get()
            .await?;
        for mut publication in publications {
            if let Ok(content) = publication.content() {
                publication.write_content(content, sealed).await?;
            }
            PublicationRevision::sync_sealing(firm_id, publication.id, sealed).await?;
        }
        Ok(())
    }
}

impl PublicationRevision {
    pub fn payload(&self) -> Result<serde_json::Value, Unreadable> {
        let sealed = self.sealed_payload.read("publication_revisions", self.id)?;
        Ok(sealed.map_or_else(|| self.raw_payload.clone(), |sealed| sealed.0.clone()))
    }

    /// Rewrites one publication's revisions encrypted or plain (re-encrypting with the current key).
    pub async fn sync_sealing(firm_id: i64, publication_id: i64, sealed: bool) -> laravel::Result<()> {
        let revisions = PublicationRevision::query()
            .filter(PublicationRevision::firm_id.eq(firm_id) & PublicationRevision::publication_id.eq(publication_id))
            .get()
            .await?;
        for mut revision in revisions {
            let Ok(payload) = revision.payload() else {
                continue;
            };
            if sealed {
                let empty_raw = json!({});
                update!(revision {
                    raw_payload: empty_raw,
                    sealed_payload: Some(SealedPayload(payload)),
                })
                .await?;
            } else if revision.sealed_payload.is_some() {
                update!(revision {
                    raw_payload: payload,
                    sealed_payload: None::<SealedPayload>,
                })
                .await?;
            }
        }
        Ok(())
    }
}

/// The previous payload, kept whenever the source content changes (append-only).
#[model]
pub struct PublicationRevision {
    pub id: i64,
    pub firm_id: i64,
    pub publication_id: i64,
    #[serde(skip)]
    pub raw_payload: serde_json::Value,
    pub content_sha256: String,
    /// The payload, encrypted, when the publication's case is sealed; `raw_payload` is then `{}`.
    #[default]
    #[serde(skip)]
    pub sealed_payload: LenientEncrypted<SealedPayload>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Audit row for one source query of an import run.
#[model]
pub struct PublicationImportRun {
    pub id: i64,
    pub firm_id: i64,
    pub source: String,
    pub query_kind: String,
    /// Redacted query identifier, never the full OAB or CNJ number.
    pub query_key: String,
    pub date_from: civil::Date,
    pub date_to: civil::Date,
    pub started_at: Timestamp,
    pub finished_at: Option<Timestamp>,
    pub http_status: Option<i32>,
    #[default]
    pub requests: i32,
    #[default]
    pub items_seen: i32,
    #[default]
    pub items_kept: i32,
    #[default]
    pub items_new: i32,
    #[default]
    pub items_changed: i32,
    #[default]
    pub items_cancelled: i32,
    pub error: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// A deadline created from a publication (#91 uses it to flag deadlines of cancelled publications).
#[model]
pub struct PublicationDeadline {
    pub id: i64,
    pub firm_id: i64,
    pub publication_id: i64,
    pub deadline_id: i64,
    pub created_by_id: Option<i64>,
    /// The publication went to another case and nobody said yet that the deadline belongs to its own (#519).
    pub moved_at: Option<Timestamp>,
    pub move_checked_at: Option<Timestamp>,
    pub move_checked_by_id: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct PublicationPolicy;

#[policy]
impl PublicationPolicy {
    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        Self::has(user, firm_id, "law.publications.view").await
    }

    pub async fn view(user: &User, publication: &Publication) -> bool {
        Self::has(user, publication.firm_id, "law.publications.view").await
    }

    /// Linking, dismissing and creating deadlines from a publication.
    pub async fn manage(user: &User, publication: &Publication) -> bool {
        Self::has(user, publication.firm_id, "law.publications.manage").await
    }

    pub async fn manage_any(user: &User, firm_id: i64) -> bool {
        Self::has(user, firm_id, "law.publications.manage").await
    }
}

impl PublicationPolicy {
    async fn has(user: &User, firm_id: i64, permission: &str) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, permission)
            .await
            .unwrap_or(false)
    }
}

#[factory(Publication)]
pub struct PublicationFactory;

impl PublicationFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Publication> {
        let now = laravel::now().timestamp();
        create!(Publication {
            firm_id: 1,
            source: "fake",
            source_id: format!("{}", fake.unique().number::<u32>(1..=999_999_999)),
            tribunal: "TJSP",
            availability_date: civil::date(2026, 12, 1),
            raw_text: "<p>Intimação de teste.</p>",
            raw_payload: json!({}),
            content_sha256: "0".repeat(64),
            status: STATUS_UNMATCHED,
            first_seen_at: now,
            last_seen_at: now,
        })
    }

    pub fn dismissed(self) -> Self {
        self.state(|publication, _| {
            publication
                .status(STATUS_DISMISSED)
                .dismissed_reason(Some("Sem relação com o escritório".to_string()))
        })
    }
}
