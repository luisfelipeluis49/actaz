use super::*;

pub(super) async fn store(
    source_key: &str,
    firm_id: i64,
    matcher: &Matcher,
    item: &RawPublication,
    counts: &mut QueryCounts,
) -> laravel::Result<()> {
    let existing = Publication::query()
        .filter(
            Publication::firm_id.eq(firm_id)
                & Publication::source.eq(source_key)
                & Publication::source_id.eq(item.source_id.clone()),
        )
        .first()
        .await?;

    match existing {
        Some(publication) => {
            counts.kept += 1;
            refresh(publication, matcher, item, counts).await
        }
        None => {
            let Some(found) = matcher.find(item).await? else {
                return Ok(());
            };
            counts.kept += 1;
            counts.new += 1;
            if item.is_cancelled() {
                counts.cancelled += 1;
            }
            insert(source_key, firm_id, matcher, found, item).await
        }
    }
}

pub(super) async fn insert(
    source_key: &str,
    firm_id: i64,
    matcher: &Matcher,
    found: Match,
    item: &RawPublication,
) -> laravel::Result<()> {
    let row = new_row(source_key, firm_id, matcher, found, item).await?;
    let mut publication = create_row(item, &row).await?;
    publication.sync_sealing().await?;
    queue_rag_index(&publication).await;
    let is_sealed = row.sealed || publication.sealed_content.is_some();
    crate::services::webhooks_outbound::enqueue_event(
        firm_id,
        crate::services::webhooks_outbound::EVENT_PUBLICATION_CAPTURED,
        "publication",
        publication.id,
        is_sealed,
    )
    .await?;
    record_import(&row, publication.id, item.is_cancelled()).await
}

/// The computed fields of a publication row that is about to be created.
struct NewRow<'a> {
    source_key: &'a str,
    firm_id: i64,
    legal_case_id: Option<i64>,
    match_reason: &'static str,
    status: &'static str,
    suggested_user_id: Option<i64>,
    sealed: bool,
    publication_date: Option<Date>,
    rule_version: Option<String>,
    now: Timestamp,
}

async fn new_row<'a>(
    source_key: &'a str,
    firm_id: i64,
    matcher: &Matcher,
    found: Match,
    item: &RawPublication,
) -> laravel::Result<NewRow<'a>> {
    let (legal_case_id, match_reason, status, suggested_user_id) = match found {
        Match::Case(case_id) => (
            Some(case_id),
            MATCH_CNJ_NUMBER,
            STATUS_MATCHED,
            matcher.suggested_user(item),
        ),
        Match::Oab(user_id) => (None, MATCH_OAB, STATUS_UNMATCHED, Some(user_id)),
    };
    let (publication_date, rule_version) = publication_date(firm_id, item).await;
    let now = laravel::now().timestamp();
    // A sealed case's publication is encrypted before its first write, so no plaintext row ever exists (#28).
    let sealed = Publication::case_is_sealed(firm_id, legal_case_id).await?;
    Ok(NewRow {
        source_key,
        firm_id,
        legal_case_id,
        match_reason,
        status,
        suggested_user_id,
        sealed,
        publication_date,
        rule_version,
        now,
    })
}

async fn create_row(item: &RawPublication, row: &NewRow<'_>) -> laravel::Result<Publication> {
    let (plain, sealed_content) = content_of(item).stored(row.sealed);
    create!(Publication {
        firm_id: row.firm_id,
        source: row.source_key,
        source_id: item.source_id.clone(),
        source_hash: plain.source_hash,
        source_url: plain.source_url,
        tribunal: item.tribunal.clone(),
        court_unit: item.court_unit.clone(),
        court_unit_source_id: item.court_unit_source_id.clone(),
        case_number: plain.case_number,
        communication_type: item.communication_type.clone(),
        document_type: item.document_type.clone(),
        procedural_class: item.procedural_class.clone(),
        medium: item.medium.clone(),
        availability_date: item.availability_date,
        publication_date: row.publication_date,
        publication_rule_version: row.rule_version.clone(),
        raw_text: plain.raw_text,
        raw_payload: plain.raw_payload,
        sealed_content: sealed_content,
        content_sha256: item.content_sha256.clone(),
        source_active: !item.is_cancelled(),
        cancelled_on: item.cancelled_on,
        cancellation_reason: item.cancellation_reason.clone(),
        legal_case_id: row.legal_case_id,
        match_reason: Some(row.match_reason.to_string()),
        suggested_user_id: row.suggested_user_id,
        status: row.status,
        first_seen_at: row.now,
        last_seen_at: row.now,
    })
    .await
}

/// Queues the RAG index for a publication that is readable: not sealed and not discarded.
async fn queue_rag_index(publication: &Publication) {
    if publication.sealed_content.is_none() && publication.status != "discarded" {
        let _ = laravel::queue::dispatch(crate::services::rag::jobs::IndexRagSource {
            firm_id: publication.firm_id,
            source_type: crate::models::rag_chunk::SOURCE_PUBLICATION.to_string(),
            source_id: publication.id,
        })
        .await;
    }
}

async fn record_import(row: &NewRow<'_>, publication_id: i64, cancelled: bool) -> laravel::Result<()> {
    record_activity(
        Some(row.firm_id),
        None,
        "publication.imported",
        Some(SUBJECT_TYPE),
        Some(publication_id),
        json!({
            "source": row.source_key,
            "match_reason": row.match_reason,
            "legal_case_id": row.legal_case_id,
            "cancelled": cancelled,
        }),
    )
    .await?;
    Ok(())
}

/// Same content: only `last_seen_at`. Changed content: keep the previous payload as a revision, then update.
pub(super) async fn refresh(
    mut publication: Publication,
    matcher: &Matcher,
    item: &RawPublication,
    counts: &mut QueryCounts,
) -> laravel::Result<()> {
    let now: Timestamp = laravel::now().timestamp();
    let late_case = if publication.legal_case_id.is_none() && publication.status == STATUS_UNMATCHED {
        matcher.case_for(item).await?
    } else {
        None
    };

    if publication.content_sha256 == item.content_sha256 && publication.content().is_err() {
        // The source sent the same content again, so what no key opens is written anew (#519).
        publication.write_content(content_of(item), true).await?;
    }

    if publication.content_sha256 == item.content_sha256 && late_case.is_none() {
        update!(publication { last_seen_at: now }).await?;
        return Ok(());
    }

    if publication.content_sha256 != item.content_sha256 {
        revise(&mut publication, item, counts, now).await?;
    }

    if let Some(case_id) = late_case {
        link_late_case(&mut publication, case_id, now).await?;
    }

    Ok(())
}

/// Content changed: archive the previous payload as a revision, then update the row and its content.
async fn revise(
    publication: &mut Publication,
    item: &RawPublication,
    counts: &mut QueryCounts,
    now: Timestamp,
) -> laravel::Result<()> {
    counts.changed += 1;
    let newly_cancelled = item.is_cancelled() && !publication.is_cancelled();
    if newly_cancelled {
        counts.cancelled += 1;
    }

    let previous_sha256 = publication.content_sha256.clone();
    let sealed = publication.sealed_content.is_some();
    match publication.content() {
        Ok(previous) => archive_revision(publication, previous.raw_payload, sealed).await?,
        Err(Unreadable) => archive_unreadable(publication).await?,
    }

    update_fields(publication, item, now).await?;
    // Plain or encrypted, as the linked case requires (#28); `sync_sealing` then covers the new revision.
    let content = PublicationContent {
        case_number: publication
            .real_case_number()
            .unwrap_or_else(|_| item.case_number.clone()),
        ..content_of(item)
    };
    publication.write_content(content, sealed).await?;
    publication.sync_sealing().await?;
    queue_rag_index(publication).await;
    record_revision(publication, newly_cancelled).await?;
    // Deadlines created from it are flagged for a lawyer's decision, never changed here (#91)...
    flag_derived_deadlines(publication, &previous_sha256, item.is_cancelled()).await?;
    Ok(())
}

async fn update_fields(publication: &mut Publication, item: &RawPublication, now: Timestamp) -> laravel::Result<()> {
    let (publication_date, rule_version) = publication_date(publication.firm_id, item).await;
    update!(publication {
        court_unit: item.court_unit.clone(),
        communication_type: item.communication_type.clone(),
        document_type: item.document_type.clone(),
        procedural_class: item.procedural_class.clone(),
        availability_date: item.availability_date,
        publication_date: publication_date,
        publication_rule_version: rule_version,
        content_sha256: item.content_sha256.clone(),
        source_active: !item.is_cancelled(),
        cancelled_on: item.cancelled_on,
        cancellation_reason: item.cancellation_reason.clone(),
        last_seen_at: now,
    })
    .await?;
    Ok(())
}

async fn record_revision(publication: &Publication, newly_cancelled: bool) -> laravel::Result<()> {
    record_activity(
        Some(publication.firm_id),
        None,
        if newly_cancelled {
            "publication.cancelled"
        } else {
            "publication.revised"
        },
        Some(SUBJECT_TYPE),
        Some(publication.id),
        json!({ "source": publication.source }),
    )
    .await?;
    Ok(())
}

async fn archive_revision(
    publication: &Publication,
    previous_payload: serde_json::Value,
    sealed: bool,
) -> laravel::Result<()> {
    create!(PublicationRevision {
        firm_id: publication.firm_id,
        publication_id: publication.id,
        raw_payload: if sealed { json!({}) } else { previous_payload.clone() },
        sealed_payload: sealed.then(|| SealedPayload(previous_payload)),
        content_sha256: publication.content_sha256.clone(),
    })
    .await?;
    Ok(())
}

/// The revision keeps the bytes that no key opens: the content before the change may still be recovered (#519).
async fn archive_unreadable(publication: &Publication) -> laravel::Result<()> {
    let (firm_id, id) = (publication.firm_id, publication.id);
    db::query!(
        "INSERT INTO publication_revisions
            (firm_id, publication_id, raw_payload, sealed_payload, content_sha256, created_at, updated_at)
         SELECT firm_id, id, jsonb_build_object(), sealed_content, content_sha256, now(), now()
         FROM publications WHERE firm_id = {firm_id} AND id = {id}"
    )
    .insert()
    .await?;
    Ok(())
}

async fn link_late_case(publication: &mut Publication, case_id: i64, now: Timestamp) -> laravel::Result<()> {
    db::transaction(async |_| {
        withdraw_moved_publication(publication.firm_id, publication.id, case_id).await?;
        update!(publication {
            legal_case_id: Some(case_id),
            match_reason: Some(MATCH_CNJ_NUMBER.to_string()),
            status: STATUS_MATCHED,
            last_seen_at: now,
        })
        .await?;
        publication.sync_sealing().await
    })
    .await?;
    record_activity(
        Some(publication.firm_id),
        None,
        "publication.matched",
        Some(SUBJECT_TYPE),
        Some(publication.id),
        json!({ "legal_case_id": case_id, "match_reason": MATCH_CNJ_NUMBER }),
    )
    .await?;
    Ok(())
}

/// The content a sealed case's publication keeps encrypted (`Publication::content`).
pub(super) fn content_of(item: &RawPublication) -> PublicationContent {
    PublicationContent {
        raw_text: item.text.clone(),
        raw_payload: item.payload.clone(),
        case_number: item.case_number.clone(),
        source_url: item.source_url.clone(),
        source_hash: item.source_hash.clone(),
    }
}

/// Publication date via the deadline engine (CPC Art. 224 §2º; Lei 11.419/2006 Art. 4º §3º: "o primeiro dia
/// útil seguinte ao da disponibilização"), with the court from the CNJ number. Never computed by hand.
///
/// The only place the import touches the court calendar: the firm's per-court calendar (#25), so local holidays
/// and suspensions move the publication date too.
pub async fn publication_date(firm_id: i64, item: &RawPublication) -> (Option<Date>, Option<String>) {
    let request = DeadlineRequest {
        kind: DeadlineKind::Procedural,
        trigger_kind: TriggerKind::Availability,
        trigger_date: item.availability_date,
        length: 1,
        unit: LengthUnit::BusinessDays,
        doubled_reason: None,
        substantive_nature: None,
        court: publishing_court(&item.tribunal, item.case_number.as_deref()),
        soft_offset_days: 0,
        alternate_trigger: None,
        recess: None,
    };

    let Ok(calendar) = court_calendar(firm_id, &request.court, request.trigger_date).await else {
        return (None, None);
    };
    match calendar.calculate(&request) {
        Ok(calculation) => (calculation.publication_date, Some(calculation.rule_version)),
        Err(_) => (None, None),
    }
}
