use std::collections::HashSet;

use laravel::auth::policy;
use laravel::db;
use laravel::model::{Faker, IntoCreate, create, factory, model, update};
use laravel::prelude::Enum;
use laravel::time::{Timestamp, civil::Date};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::models::court::{Court, CourtCalendarYear, CourtUnit};
use crate::models::deadline_review::recalculate_for_entry_change;
use crate::models::{FirmUser, User, record_activity};
use crate::support::deadlines::{
    CalendarEntryRef, CalendarEntryType, CourtCalendar, CourtRef, LocalCalendarEntry, OutageDetails,
};

pub const CALENDAR_VIEW_PERMISSION: &str = "law.calendar.view";
pub const CALENDAR_MANAGE_PERMISSION: &str = "law.calendar.manage";

/// Which deadlines an entry can affect (spike 0008 §7.5 applicability rule).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum CalendarScope {
    /// Every court, e.g. a CNJ national act.
    National,
    /// Every court of one CNJ segment (`J`), e.g. 4 for the Justiça Federal.
    Segment,
    /// One tribunal (`J.TR`).
    Tribunal,
    /// One court unit and its descendants.
    Unit,
}

/// Which records the entry covers. Only `all` is applied while cases do not record their medium.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum AppliesTo {
    All,
    Electronic,
    Physical,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum CalendarEntryStatus {
    /// Imported or seeded but unverified; never applied until a user approves it for their firm.
    Suggested,
    Active,
    Revoked,
    /// A suggestion a firm decided not to use.
    Rejected,
}

/// One revision of a calendar entry. Content is append-only: a change adds a revision with the same `entry_key`,
/// and only the previous row's `is_current` flag flips (ADR 0012).
#[model]
pub struct CalendarEntry {
    pub id: i64,
    pub entry_key: String,
    pub revision: i32,
    #[default]
    pub is_current: bool,
    /// `None` = global reference data (seeded or imported); otherwise owned by that firm.
    pub firm_id: Option<i64>,
    pub scope: CalendarScope,
    pub segment: Option<i32>,
    pub court_id: Option<i64>,
    pub court_unit_id: Option<i64>,
    pub applies_to: AppliesTo,
    pub entry_type: CalendarEntryType,
    pub starts_on: Date,
    pub ends_on: Date,
    pub starts_at: Option<Timestamp>,
    pub ends_at: Option<Timestamp>,
    pub title: String,
    pub legal_basis: String,
    pub source_url: Option<String>,
    pub status: CalendarEntryStatus,
    pub change_reason: Option<String>,
    pub created_by_id: Option<i64>,
    pub import_source: Option<String>,
    pub import_external_id: Option<String>,
    /// Outage entries only (#98, item 6): minutes of outage between 06h and 23h.
    pub outage_daytime_minutes: Option<i32>,
    /// Outage entries only (#98): any outage between 23h and 24h.
    pub outage_late_night: Option<bool>,
    /// Outage entries only (#98): a court act grants the extension. All three NULL = recorded before #98, treated as
    /// granted so the entry keeps its effect.
    pub outage_extension_granted: Option<bool>,
    /// Holidays only: the day is also a civil holiday under state or municipal law, so it extends extrajudicial
    /// substantive deadlines (Código Civil Art. 132 §1º). NULL or `false` = court-only (the earlier date).
    pub civil_holiday: Option<bool>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// The editable content of an entry, shared by creation, revision, approval and seeding.
#[derive(Clone, Debug, PartialEq)]
pub struct EntryFields {
    pub scope: CalendarScope,
    pub segment: Option<i32>,
    pub court_id: Option<i64>,
    pub court_unit_id: Option<i64>,
    pub applies_to: AppliesTo,
    pub entry_type: CalendarEntryType,
    pub starts_on: Date,
    pub ends_on: Date,
    pub starts_at: Option<Timestamp>,
    pub ends_at: Option<Timestamp>,
    pub title: String,
    pub legal_basis: String,
    pub source_url: Option<String>,
    /// Holidays only: also a state or municipal civil holiday (Código Civil Art. 132 §1º). Ignored for other types.
    pub civil_holiday: bool,
}

/// Outage details of a revision (#98, item 6), kept apart from [`EntryFields`] so seeders and importers that build
/// `EntryFields` keep compiling. All `None` = not recorded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OutageFields {
    pub daytime_minutes: Option<i32>,
    pub late_night: Option<bool>,
    pub extension_granted: Option<bool>,
}

impl OutageFields {
    pub fn is_recorded(&self) -> bool {
        self.daytime_minutes.is_some() || self.late_night.is_some() || self.extension_granted.is_some()
    }
}

pub struct CalendarEntryPolicy;

#[policy]
impl CalendarEntryPolicy {
    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        has(user, firm_id, CALENDAR_VIEW_PERMISSION).await
    }

    /// Global entries are readable by every firm; firm entries only by their firm.
    pub async fn view(user: &User, entry: &CalendarEntry) -> bool {
        match entry.firm_id {
            Some(firm_id) => has(user, firm_id, CALENDAR_VIEW_PERMISSION).await,
            None => match FirmUser::active_for_user(user.id).await {
                Ok(Some(membership)) => has(user, membership.firm_id, CALENDAR_VIEW_PERMISSION).await,
                _ => false,
            },
        }
    }

    pub async fn create(user: &User, firm_id: i64) -> bool {
        has(user, firm_id, CALENDAR_MANAGE_PERMISSION).await
    }

    /// Revising or revoking: only the owning firm's entries. Global reference data is read-only for firms.
    pub async fn update(user: &User, entry: &CalendarEntry) -> bool {
        match entry.firm_id {
            Some(firm_id) => entry.is_current && has(user, firm_id, CALENDAR_MANAGE_PERMISSION).await,
            None => false,
        }
    }

    /// Approving or rejecting a suggestion for the user's own firm.
    pub async fn review_suggestion(user: &User, entry: &CalendarEntry) -> bool {
        if !entry.is_current || entry.status != CalendarEntryStatus::Suggested {
            return false;
        }
        let firm_id = match entry.firm_id {
            Some(firm_id) => firm_id,
            None => match FirmUser::active_for_user(user.id).await {
                Ok(Some(membership)) => membership.firm_id,
                _ => return false,
            },
        };
        has(user, firm_id, CALENDAR_MANAGE_PERMISSION).await
    }
}

async fn has(user: &User, firm_id: i64, permission: &str) -> bool {
    FirmUser::user_has_permission(user.id, firm_id, permission)
        .await
        .unwrap_or(false)
}

impl CalendarEntry {
    pub fn is_global(&self) -> bool {
        self.firm_id.is_none()
    }

    pub fn fields(&self) -> EntryFields {
        EntryFields {
            scope: self.scope,
            segment: self.segment,
            court_id: self.court_id,
            court_unit_id: self.court_unit_id,
            applies_to: self.applies_to,
            entry_type: self.entry_type,
            starts_on: self.starts_on,
            ends_on: self.ends_on,
            starts_at: self.starts_at,
            ends_at: self.ends_at,
            title: self.title.clone(),
            legal_basis: self.legal_basis.clone(),
            source_url: self.source_url.clone(),
            civil_holiday: self.is_civil_holiday(),
        }
    }

    /// A holiday entry that is also a civil holiday (state or municipal law).
    pub fn is_civil_holiday(&self) -> bool {
        self.entry_type == CalendarEntryType::Holiday && self.civil_holiday == Some(true)
    }

    pub fn outage_fields(&self) -> OutageFields {
        OutageFields {
            daytime_minutes: self.outage_daytime_minutes,
            late_night: self.outage_late_night,
            extension_granted: self.outage_extension_granted,
        }
    }

    /// The engine's view of the outage: `None` for other entry types and for outage entries recorded before #98
    /// (which the engine treats as "a court act grants the extension").
    pub fn outage_details(&self) -> Option<OutageDetails> {
        let fields = self.outage_fields();
        if self.entry_type != CalendarEntryType::SystemUnavailability || !fields.is_recorded() {
            return None;
        }
        Some(OutageDetails {
            daytime_minutes: fields.daytime_minutes.and_then(|m| u32::try_from(m).ok()).unwrap_or(0),
            late_night: fields.late_night.unwrap_or(false),
            extension_granted: fields.extension_granted.unwrap_or(false),
        })
    }

    pub fn entry_ref(&self) -> CalendarEntryRef {
        CalendarEntryRef {
            entry_key: self.entry_key.clone(),
            revision: self.revision,
        }
    }

    /// The current revision with this id that the firm may see (global or its own), or 404.
    pub async fn find_visible(firm_id: i64, id: i64) -> laravel::Result<CalendarEntry> {
        CalendarEntry::query()
            .filter(CalendarEntry::id.eq(id) & CalendarEntry::is_current.eq(true))
            .filter(CalendarEntry::firm_id.is_null() | CalendarEntry::firm_id.eq(firm_id))
            .first()
            .await?
            .ok_or_else(|| laravel::abort(404))
    }

    /// Every revision of an entry, newest first (for the history shown on the calendar page).
    pub async fn history(&self) -> laravel::Result<Vec<CalendarEntry>> {
        CalendarEntry::query()
            .filter(CalendarEntry::entry_key.eq(&self.entry_key))
            .order_by(CalendarEntry::revision.desc())
            .get()
            .await
    }

    /// Creates a firm-owned entry that takes effect immediately, then flags affected deadlines.
    pub async fn create_for_firm(firm_id: i64, actor: &User, fields: EntryFields) -> laravel::Result<CalendarEntry> {
        Self::create_for_firm_with_outage(firm_id, actor, fields, OutageFields::default()).await
    }

    /// [`CalendarEntry::create_for_firm`] with the outage details of a `system_unavailability` entry (#98).
    pub async fn create_for_firm_with_outage(
        firm_id: i64,
        actor: &User,
        fields: EntryFields,
        outage: OutageFields,
    ) -> laravel::Result<CalendarEntry> {
        let entry = insert_revision_with_outage(
            str_uuid(),
            1,
            Some(firm_id),
            fields,
            outage,
            CalendarEntryStatus::Active,
            None,
            Some(actor.id),
            None,
        )
        .await?;

        log(&entry, firm_id, actor, "calendar_entry.created").await?;
        recalculate_for_entry_change(None, &entry, Some(actor.id)).await?;

        Ok(entry)
    }

    /// Adds a revision with new content. The old revision stays stored; deadlines are flagged, never changed.
    pub async fn revise(self, actor: &User, fields: EntryFields, reason: String) -> laravel::Result<CalendarEntry> {
        let outage = self.outage_fields();
        self.revise_with_outage(actor, fields, outage, reason).await
    }

    /// [`CalendarEntry::revise`] with new outage details (#98).
    pub async fn revise_with_outage(
        self,
        actor: &User,
        fields: EntryFields,
        outage: OutageFields,
        reason: String,
    ) -> laravel::Result<CalendarEntry> {
        let firm_id = self.firm_id.ok_or_else(|| laravel::abort(403))?;
        let next = self
            .next_revision(fields, outage, self.status, Some(reason), actor)
            .await?;

        log(&next, firm_id, actor, "calendar_entry.revised").await?;
        recalculate_for_entry_change(Some(&self), &next, Some(actor.id)).await?;

        Ok(next)
    }

    /// Revokes the entry with a new revision. Revocation is the safety-relevant direction (spike 0008 §6).
    pub async fn revoke(self, actor: &User, reason: String) -> laravel::Result<CalendarEntry> {
        let firm_id = self.firm_id.ok_or_else(|| laravel::abort(403))?;
        let next = self
            .next_revision(
                self.fields(),
                self.outage_fields(),
                CalendarEntryStatus::Revoked,
                Some(reason),
                actor,
            )
            .await?;

        log(&next, firm_id, actor, "calendar_entry.revoked").await?;
        recalculate_for_entry_change(Some(&self), &next, Some(actor.id)).await?;

        Ok(next)
    }

    /// Approves a suggestion for one firm (owner decision, ADR 0012): a firm suggestion becomes active in a new
    /// revision; a global suggestion is copied into an active entry owned by the firm and stays global.
    pub async fn approve_for_firm(
        self,
        firm_id: i64,
        actor: &User,
        fields: EntryFields,
    ) -> laravel::Result<CalendarEntry> {
        let outage = self.outage_fields();
        self.approve_for_firm_with_outage(firm_id, actor, fields, outage).await
    }

    /// [`CalendarEntry::approve_for_firm`] with the outage details confirmed by the reviewer (#98).
    pub async fn approve_for_firm_with_outage(
        self,
        firm_id: i64,
        actor: &User,
        fields: EntryFields,
        outage: OutageFields,
    ) -> laravel::Result<CalendarEntry> {
        let approved = if self.firm_id == Some(firm_id) {
            self.next_revision(
                fields,
                outage,
                CalendarEntryStatus::Active,
                Some("Sugestão aprovada".to_string()),
                actor,
            )
            .await?
        } else {
            insert_revision_with_outage(
                str_uuid(),
                1,
                Some(firm_id),
                fields,
                outage,
                CalendarEntryStatus::Active,
                Some("Sugestão aprovada".to_string()),
                Some(actor.id),
                Some(self.import_identity()),
            )
            .await?
        };

        log(&approved, firm_id, actor, "calendar_entry.suggestion_approved").await?;
        recalculate_for_entry_change(None, &approved, Some(actor.id)).await?;

        Ok(approved)
    }

    /// Records that the firm will not use a suggestion, so the inbox stops showing it. Nothing is applied.
    pub async fn reject_for_firm(
        self,
        firm_id: i64,
        actor: &User,
        reason: Option<String>,
    ) -> laravel::Result<CalendarEntry> {
        let reason = Some(reason.unwrap_or_else(|| "Sugestão rejeitada".to_string()));
        let rejected = if self.firm_id == Some(firm_id) {
            self.next_revision(
                self.fields(),
                self.outage_fields(),
                CalendarEntryStatus::Rejected,
                reason,
                actor,
            )
            .await?
        } else {
            insert_revision_with_outage(
                str_uuid(),
                1,
                Some(firm_id),
                self.fields(),
                self.outage_fields(),
                CalendarEntryStatus::Rejected,
                reason,
                Some(actor.id),
                Some(self.import_identity()),
            )
            .await?
        };

        log(&rejected, firm_id, actor, "calendar_entry.suggestion_rejected").await?;

        Ok(rejected)
    }

    fn import_identity(&self) -> (String, String) {
        (
            self.import_source.clone().unwrap_or_else(|| "suggestion".to_string()),
            self.import_external_id
                .clone()
                .unwrap_or_else(|| self.entry_key.clone()),
        )
    }

    async fn next_revision(
        &self,
        fields: EntryFields,
        outage: OutageFields,
        status: CalendarEntryStatus,
        reason: Option<String>,
        actor: &User,
    ) -> laravel::Result<CalendarEntry> {
        let previous_id = self.id;
        let key = self.entry_key.clone();
        let revision = self.revision + 1;
        let firm_id = self.firm_id;
        let import = self.import_source.clone().zip(self.import_external_id.clone());
        let actor_id = actor.id;

        db::transaction(async move |_| {
            let mut previous = CalendarEntry::find_or_fail(previous_id).await?;
            if !previous.is_current {
                return Err(laravel::abort(409));
            }
            update!(previous { is_current: false }).await?;

            insert_revision_with_outage(
                key,
                revision,
                firm_id,
                fields,
                outage,
                status,
                reason,
                Some(actor_id),
                import,
            )
            .await
        })
        .await
    }
}

/// Inserts one revision row. Used for firm writes, seeding and imports. Records no outage details: an outage entry
/// inserted this way is treated as "a court act grants the extension" (#98).
#[allow(clippy::too_many_arguments)]
pub async fn insert_revision(
    entry_key: String,
    revision: i32,
    firm_id: Option<i64>,
    fields: EntryFields,
    status: CalendarEntryStatus,
    change_reason: Option<String>,
    created_by_id: Option<i64>,
    import: Option<(String, String)>,
) -> laravel::Result<CalendarEntry> {
    insert_revision_with_outage(
        entry_key,
        revision,
        firm_id,
        fields,
        OutageFields::default(),
        status,
        change_reason,
        created_by_id,
        import,
    )
    .await
}

/// [`insert_revision`] with outage details (#98). They are stored only for `system_unavailability` entries.
#[allow(clippy::too_many_arguments)]
pub async fn insert_revision_with_outage(
    entry_key: String,
    revision: i32,
    firm_id: Option<i64>,
    fields: EntryFields,
    outage: OutageFields,
    status: CalendarEntryStatus,
    change_reason: Option<String>,
    created_by_id: Option<i64>,
    import: Option<(String, String)>,
) -> laravel::Result<CalendarEntry> {
    let (import_source, import_external_id) = import.unzip();
    let outage = if fields.entry_type == CalendarEntryType::SystemUnavailability {
        outage
    } else {
        OutageFields::default()
    };

    create!(CalendarEntry {
        entry_key,
        revision,
        firm_id,
        scope: fields.scope,
        segment: fields.segment,
        court_id: fields.court_id,
        court_unit_id: fields.court_unit_id,
        applies_to: fields.applies_to,
        entry_type: fields.entry_type,
        starts_on: fields.starts_on,
        ends_on: fields.ends_on,
        starts_at: fields.starts_at,
        ends_at: fields.ends_at,
        title: fields.title,
        legal_basis: fields.legal_basis,
        source_url: fields.source_url,
        civil_holiday: (fields.entry_type == CalendarEntryType::Holiday && fields.civil_holiday).then_some(true),
        status,
        change_reason,
        created_by_id,
        import_source,
        import_external_id,
        outage_daytime_minutes: outage.daytime_minutes,
        outage_late_night: outage.late_night,
        outage_extension_granted: outage.extension_granted,
    })
    .await
}

async fn log(entry: &CalendarEntry, firm_id: i64, actor: &User, action: &str) -> laravel::Result<()> {
    record_activity(
        Some(firm_id),
        Some(actor.id),
        action,
        Some("calendar_entry"),
        Some(entry.id),
        json!({
            "entry_key": entry.entry_key,
            "revision": entry.revision,
            "status": entry.status,
            "entry_type": entry.entry_type,
            "starts_on": entry.starts_on,
            "ends_on": entry.ends_on,
            "outage_daytime_minutes": entry.outage_daytime_minutes,
            "outage_late_night": entry.outage_late_night,
            "outage_extension_granted": entry.outage_extension_granted,
            "civil_holiday": entry.civil_holiday,
        }),
    )
    .await?;
    Ok(())
}

fn str_uuid() -> String {
    laravel::str::uuid().to_string()
}

/// Suggestions the firm still has to decide on: global or its own, minus those it already approved or rejected.
pub async fn pending_suggestions(firm_id: i64) -> laravel::Result<Vec<CalendarEntry>> {
    let suggestions = CalendarEntry::query()
        .filter(CalendarEntry::is_current.eq(true) & CalendarEntry::status.eq(CalendarEntryStatus::Suggested))
        .filter(CalendarEntry::firm_id.is_null() | CalendarEntry::firm_id.eq(firm_id))
        .order_by(CalendarEntry::starts_on.asc())
        .order_by(CalendarEntry::id.asc())
        .get()
        .await?;

    let decided: HashSet<(String, String)> = CalendarEntry::query()
        .filter(CalendarEntry::firm_id.eq(firm_id) & CalendarEntry::import_source.is_not_null())
        .get()
        .await?
        .into_iter()
        .filter_map(|e| e.import_source.zip(e.import_external_id))
        .collect();

    Ok(suggestions
        .into_iter()
        .filter(|s| s.firm_id.is_some() || !decided.contains(&s.import_identity()))
        .collect())
}

/// Loads the per-court calendar for a firm's deadline (spike 0008 §7.5), so the engine itself stays pure.
///
/// Applies active, current entries that are global or the firm's own, whose scope matches the court, and that end on
/// or after `from`. Entries limited to electronic or physical records are reported but not applied.
pub async fn court_calendar(firm_id: i64, court: &CourtRef, from: Date) -> laravel::Result<CourtCalendar> {
    let court_row = Court::for_ref(court).await?;

    let mut scopes = vec![CalendarEntry::scope.eq(CalendarScope::National)];
    if let Some(segment) = court.segment {
        scopes.push(CalendarEntry::scope.eq(CalendarScope::Segment) & CalendarEntry::segment.eq(i32::from(segment)));
    }
    if let Some(row) = &court_row {
        scopes.push(CalendarEntry::scope.eq(CalendarScope::Tribunal) & CalendarEntry::court_id.eq(row.id));
        let units = CourtUnit::chain_for(row, court).await?;
        if !units.is_empty() {
            scopes.push(CalendarEntry::scope.eq(CalendarScope::Unit) & CalendarEntry::court_unit_id.is_in(units));
        }
    }

    let rows = CalendarEntry::query()
        .filter(CalendarEntry::is_current.eq(true) & CalendarEntry::status.eq(CalendarEntryStatus::Active))
        .filter(CalendarEntry::firm_id.is_null() | CalendarEntry::firm_id.eq(firm_id))
        .filter(CalendarEntry::ends_on.ge(from))
        .filter(db::any(scopes))
        .order_by(CalendarEntry::starts_on.asc())
        .order_by(CalendarEntry::id.asc())
        .get()
        .await?;

    let (applied, records_specific): (Vec<_>, Vec<_>) = rows.into_iter().partition(|e| e.applies_to == AppliesTo::All);

    let covered_years = match &court_row {
        Some(row) => CourtCalendarYear::query()
            .filter(CourtCalendarYear::court_id.eq(row.id))
            .get()
            .await?
            .into_iter()
            .filter_map(|y| i16::try_from(y.year).ok())
            .collect(),
        None => Vec::new(),
    };

    Ok(
        CourtCalendar::new(applied.iter().map(local_entry).collect(), covered_years)
            .with_records_specific(records_specific.iter().map(local_entry).collect()),
    )
}

fn local_entry(entry: &CalendarEntry) -> LocalCalendarEntry {
    LocalCalendarEntry {
        entry_ref: entry.entry_ref(),
        entry_type: entry.entry_type,
        starts_on: entry.starts_on,
        ends_on: entry.ends_on,
        title: entry.title.clone(),
        legal_basis: entry.legal_basis.clone(),
        outage: entry.outage_details(),
        civil_holiday: entry.is_civil_holiday(),
    }
}

#[factory(CalendarEntry)]
pub struct CalendarEntryFactory;

impl CalendarEntryFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<CalendarEntry> {
        let today = laravel::time::today();
        create!(CalendarEntry {
            entry_key: laravel::str::uuid().to_string(),
            revision: 1,
            scope: CalendarScope::National,
            applies_to: AppliesTo::All,
            entry_type: CalendarEntryType::Holiday,
            starts_on: today,
            ends_on: today,
            title: format!("Feriado {}", fake.word()),
            legal_basis: "Ato de teste",
            status: CalendarEntryStatus::Active,
        })
    }
}
