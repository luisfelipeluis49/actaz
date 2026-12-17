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
    let (plain, sealed_content) = content_of(item).stored(sealed);

    let mut publication = create!(Publication {
        firm_id,
        source: source_key,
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
        publication_date,
        publication_rule_version: rule_version,
        raw_text: plain.raw_text,
        raw_payload: plain.raw_payload,
        sealed_content: sealed_content,
        content_sha256: item.content_sha256.clone(),
        source_active: !item.is_cancelled(),
        cancelled_on: item.cancelled_on,
        cancellation_reason: item.cancellation_reason.clone(),
        legal_case_id,
        match_reason: Some(match_reason.to_string()),
        suggested_user_id,
        status,
        first_seen_at: now,
        last_seen_at: now,
    })
    .await?;
    publication.sync_sealing().await?;
    if publication.sealed_content.is_none() && publication.status != "discarded" {
        let _ = laravel::queue::dispatch(crate::jobs::IndexRagSource {
            firm_id,
            source_type: crate::models::rag_chunk::SOURCE_PUBLICATION.to_string(),
            source_id: publication.id,
        })
        .await;
    }

    record_activity(
        Some(firm_id),
        None,
        "publication.imported",
        Some(SUBJECT_TYPE),
        Some(publication.id),
        json!({
            "source": source_key,
            "match_reason": match_reason,
            "legal_case_id": legal_case_id,
            "cancelled": item.is_cancelled(),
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

    if publication.content_sha256 == item.content_sha256 && late_case.is_none() {
        update!(publication { last_seen_at: now }).await?;
        return Ok(());
    }

    if publication.content_sha256 != item.content_sha256 {
        counts.changed += 1;
        let newly_cancelled = item.is_cancelled() && !publication.is_cancelled();
        if newly_cancelled {
            counts.cancelled += 1;
        }

        let previous_sha256 = publication.content_sha256.clone();
        let previous_payload = publication.content().raw_payload;
        let sealed = publication.sealed_content.is_some();
        create!(PublicationRevision {
            firm_id: publication.firm_id,
            publication_id: publication.id,
            raw_payload: if sealed { json!({}) } else { previous_payload.clone() },
            sealed_payload: sealed.then(|| SealedPayload(previous_payload)),
            content_sha256: publication.content_sha256.clone(),
        })
        .await?;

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
        // Plain or encrypted, as the linked case requires (#28); `sync_sealing` then covers the new revision.
        let content = PublicationContent {
            case_number: publication.real_case_number(),
            ..content_of(item)
        };
        publication.write_content(content, sealed).await?;
        publication.sync_sealing().await?;
        if publication.sealed_content.is_none() && publication.status != "discarded" {
            let _ = laravel::queue::dispatch(crate::jobs::IndexRagSource {
                firm_id: publication.firm_id,
                source_type: crate::models::rag_chunk::SOURCE_PUBLICATION.to_string(),
                source_id: publication.id,
            })
            .await;
        }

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
        // Deadlines created from it are flagged for a lawyer's decision, never changed here (#91)...
        flag_derived_deadlines(&publication, &previous_sha256, item.is_cancelled()).await?;
    }

    if let Some(case_id) = late_case {
        update!(publication {
            legal_case_id: Some(case_id),
            match_reason: Some(MATCH_CNJ_NUMBER.to_string()),
            status: STATUS_MATCHED,
            last_seen_at: now,
        })
        .await?;
        publication.sync_sealing().await?;
        record_activity(
            Some(publication.firm_id),
            None,
            "publication.matched",
            Some(SUBJECT_TYPE),
            Some(publication.id),
            json!({ "legal_case_id": case_id, "match_reason": MATCH_CNJ_NUMBER }),
        )
        .await?;
    }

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
        court: item
            .case_number
            .as_deref()
            .and_then(CourtRef::parse)
            .unwrap_or_default(),
        soft_offset_days: 0,
        alternate_trigger: None,
    };

    let Ok(calendar) = court_calendar(firm_id, &request.court, request.trigger_date).await else {
        return (None, None);
    };
    match calendar.calculate(&request) {
        Ok(calculation) => (calculation.publication_date, Some(calculation.rule_version)),
        Err(_) => (None, None),
    }
}
