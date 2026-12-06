use laravel::crypt;
use laravel::db::{self, AnyTransaction, FromRow};
use laravel::time::civil::Date;
use serde::Serialize;

use crate::models::data_subject_request::TERMINAL_STATUSES;
use crate::models::{DataSubjectRequest, record_activity};
use crate::services::{channel_capture, crm_retention, retention};

use super::{enable_crm_erasure_in, record_event_in, restore_crm_erasure_in};

#[derive(Clone, Debug, Serialize)]
pub struct DeletionCategoryItem {
    pub category: &'static str,
    pub label: &'static str,
    pub action: &'static str,
    pub action_label: &'static str,
    pub legal_basis: Option<&'static str>,
    pub retained_until: Option<Date>,
    pub count: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct DeletionPreview {
    pub can_erase_completely: bool,
    pub requires_partial_anonymization: bool,
    pub categories: Vec<DeletionCategoryItem>,
}

#[derive(FromRow)]
struct ContactRetentionCounts {
    anonymized: bool,
    is_client: bool,
    legal_cases_count: i64,
    open_cases_count: i64,
    domicilio_count: i64,
    finance_links_count: i64,
    finance_obligation_live: bool,
    finance_retention_until: Option<Date>,
    consents_count: i64,
    interactions_count: i64,
    opportunities_count: i64,
    whatsapp_threads_count: i64,
    capture_entries_count: i64,
    portal_accesses_count: i64,
    document_requirements_count: i64,
}

#[derive(FromRow)]
struct LockedRequestRow {
    contact_id: Option<i64>,
    request_type: String,
    status: String,
    created_by_user_id: Option<i64>,
    revision: i64,
}

#[derive(FromRow)]
struct ActiveMarketingConsentRow {
    id: i64,
    purpose: String,
    authorized_address: String,
    text_version: String,
    text_hash: String,
}

pub async fn preview_deletion_decision(firm_id: i64, contact_id: i64) -> laravel::Result<DeletionPreview> {
    let finals = retention::FINAL_STATUSES;
    let counts = db::query!(
        "SELECT
            c.anonymized_at IS NOT NULL AS anonymized,
            (c.contact_type = 'client' OR EXISTS (
                SELECT 1 FROM opportunities o WHERE o.firm_id = c.firm_id AND o.contact_id = c.id AND o.status = 'won'
            )) AS is_client,
            (SELECT count(*) FROM legal_cases lc WHERE lc.firm_id = c.firm_id AND lc.contact_id = c.id) AS legal_cases_count,
            (SELECT count(*) FROM legal_cases lc WHERE lc.firm_id = c.firm_id AND lc.contact_id = c.id
                AND NOT (lc.status IN ({...finals}) AND lc.closed_on IS NOT NULL)) AS open_cases_count,
            (SELECT count(*) FROM domicilio_clients d WHERE d.firm_id = c.firm_id AND d.contact_id = c.id) AS domicilio_count,
            (SELECT count(*) FROM finance_title_links tl WHERE tl.firm_id = c.firm_id AND tl.contact_id = c.id) AS finance_links_count,
            (EXISTS(SELECT 1 FROM finance_titles t JOIN finance_title_links tl ON tl.firm_id = t.firm_id AND tl.title_id = t.id
                WHERE tl.firm_id = c.firm_id AND tl.contact_id = c.id AND t.status IN ('aberto', 'parcial'))
             OR EXISTS(SELECT 1 FROM case_fee_events e WHERE e.firm_id = c.firm_id AND (e.client_contact_id = c.id OR e.opposing_contact_id = c.id)
                AND e.stage NOT IN ('receita_realizada', 'cancelado'))) AS finance_obligation_live,
            finance_document_retention_until(c.firm_id, c.id, NULL) AS finance_retention_until,
            (SELECT count(*) FROM contact_consents cc WHERE cc.firm_id = c.firm_id AND cc.contact_id = c.id) AS consents_count,
            (SELECT count(*) FROM contact_interactions ci WHERE ci.firm_id = c.firm_id AND ci.contact_id = c.id) AS interactions_count,
            (SELECT count(*) FROM opportunities o WHERE o.firm_id = c.firm_id AND o.contact_id = c.id) AS opportunities_count,
            (SELECT count(*) FROM whatsapp_threads wt WHERE wt.firm_id = c.firm_id AND wt.contact_id = c.id) AS whatsapp_threads_count,
            (SELECT count(*) FROM channel_capture_entries ce WHERE ce.firm_id = c.firm_id AND ce.contact_id = c.id) AS capture_entries_count,
            (SELECT count(*) FROM portal_accesses pa WHERE pa.firm_id = c.firm_id AND pa.contact_id = c.id) AS portal_accesses_count,
            (SELECT count(*) FROM document_requirements dr WHERE dr.firm_id = c.firm_id AND dr.contact_id = c.id) AS document_requirements_count
         FROM contacts c
         WHERE c.firm_id = {firm_id} AND c.id = {contact_id}"
    )
    .select_one_as::<ContactRetentionCounts>()
    .await?
    .ok_or_else(|| laravel::abort(404))?;

    let today = retention::today()?;
    let finance_retained = counts.finance_obligation_live
        || counts.finance_retention_until.is_some_and(|d| today < d)
        || counts.finance_links_count > 0;
    let case_retained = counts.legal_cases_count > 0 || counts.domicilio_count > 0;
    let can_erase_completely = !counts.anonymized
        && !counts.is_client
        && !case_retained
        && !counts.finance_obligation_live
        && !counts.finance_retention_until.is_some_and(|d| today < d);

    let mut categories = Vec::new();
    categories.push(if can_erase_completely {
        DeletionCategoryItem {
            category: "crm_contact",
            label: "Cadastro CRM, oportunidades e interações",
            action: "delete",
            action_label: "Eliminar",
            legal_basis: None,
            retained_until: None,
            count: 1 + counts.opportunities_count + counts.interactions_count,
        }
    } else {
        DeletionCategoryItem {
            category: "crm_contact",
            label: "Cadastro CRM, oportunidades e interações",
            action: "anonymize",
            action_label: "Anonimizar parcialmente",
            legal_basis: Some(if counts.open_cases_count > 0 || counts.is_client {
                "Contrato / processo em andamento (LGPD art. 7º V e VI)"
            } else {
                "Obrigação legal/regulatória (LGPD art. 16 I)"
            }),
            retained_until: counts.finance_retention_until,
            count: 1 + counts.opportunities_count + counts.interactions_count,
        }
    });

    categories.push(if can_erase_completely {
        DeletionCategoryItem {
            category: "consents",
            label: "Consentimentos registrados",
            action: "delete",
            action_label: "Eliminar",
            legal_basis: None,
            retained_until: None,
            count: counts.consents_count,
        }
    } else {
        DeletionCategoryItem {
            category: "consents",
            label: "Consentimentos registrados",
            action: "anonymize",
            action_label: "Revogar marketing e manter prova",
            legal_basis: Some("Comprovação de autorização/revogação (LGPD art. 16 I)"),
            retained_until: counts.finance_retention_until,
            count: counts.consents_count,
        }
    });

    categories.push(DeletionCategoryItem {
        category: "whatsapp",
        label: "Conversas e eventos de WhatsApp",
        action: if can_erase_completely { "delete" } else { "anonymize" },
        action_label: if can_erase_completely {
            "Eliminar"
        } else {
            "Anonimizar / cancelar envio"
        },
        legal_basis: (!can_erase_completely).then_some("Exercício regular de direitos (LGPD art. 7º VI)"),
        retained_until: None,
        count: counts.whatsapp_threads_count,
    });

    categories.push(DeletionCategoryItem {
        category: "channel_capture",
        label: "Entradas de captura multicanal",
        action: "delete",
        action_label: "Eliminar",
        legal_basis: None,
        retained_until: None,
        count: counts.capture_entries_count,
    });

    categories.push(DeletionCategoryItem {
        category: "portal",
        label: "Acesso e sessões do Portal do Cliente",
        action: if can_erase_completely { "delete" } else { "anonymize" },
        action_label: if can_erase_completely {
            "Eliminar"
        } else {
            "Revogar sessões e tokens"
        },
        legal_basis: (!can_erase_completely).then_some("Auditoria de acesso (LGPD art. 16 I)"),
        retained_until: None,
        count: counts.portal_accesses_count,
    });

    if counts.legal_cases_count > 0 || counts.domicilio_count > 0 {
        categories.push(DeletionCategoryItem {
            category: "legal_cases",
            label: "Processos, prazos e Domicílio Eletrônico",
            action: "retain",
            action_label: "Manter",
            legal_basis: Some("Exercício regular de direitos em processo judicial (LGPD art. 7º VI e art. 16 I)"),
            retained_until: None,
            count: counts.legal_cases_count + counts.domicilio_count,
        });
    }

    if finance_retained {
        categories.push(DeletionCategoryItem {
            category: "finance",
            label: "Registros financeiros e fiscais",
            action: "retain",
            action_label: "Manter",
            legal_basis: Some("Obrigação legal, fiscal e contábil (LGPD art. 16 I)"),
            retained_until: counts.finance_retention_until,
            count: counts.finance_links_count,
        });
    }

    if counts.document_requirements_count > 0 {
        categories.push(DeletionCategoryItem {
            category: "document_requirements",
            label: "Documentos exigidos",
            action: if can_erase_completely { "delete" } else { "retain" },
            action_label: if can_erase_completely {
                "Eliminar"
            } else {
                "Manter vinculado ao processo"
            },
            legal_basis: (!can_erase_completely).then_some("Exercício regular de direitos (LGPD art. 7º VI)"),
            retained_until: None,
            count: counts.document_requirements_count,
        });
    }

    Ok(DeletionPreview {
        can_erase_completely,
        requires_partial_anonymization: !can_erase_completely,
        categories,
    })
}

pub async fn execute_deletion_decision(
    firm_id: i64,
    request_id: i64,
    decider_user_id: i64,
    expected_revision: i64,
    requested_status: &str,
    reason: &str,
    response_text: Option<&str>,
) -> laravel::Result<DataSubjectRequest> {
    if !matches!(requested_status, "atendida" | "negada_parcial" | "negada") {
        return Err(laravel::abort_with(422, "Status de decisão inválido."));
    }

    let trimmed_reason = reason.trim();
    if matches!(requested_status, "negada" | "negada_parcial") && trimmed_reason.is_empty() {
        return Err(laravel::abort_with(
            422,
            "Informe o motivo legal para a recusa ou anonimização parcial.",
        ));
    }

    let reason_enc = if trimmed_reason.is_empty() {
        None
    } else {
        Some(crypt::encrypt_string(trimmed_reason)?)
    };
    let response_enc = response_text
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(crypt::encrypt_string)
        .transpose()?;

    let (final_status, erased_completely) = Box::pin(db::transaction(async |tx| {
        let locked = tx
            .query(
                "SELECT contact_id, request_type, status, created_by_user_id, revision
                 FROM data_subject_requests
                 WHERE firm_id = $1 AND id = $2
                 FOR UPDATE",
            )
            .bind(firm_id)
            .bind(request_id)
            .select_one_as::<LockedRequestRow>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;

        if !matches!(
            locked.request_type.as_str(),
            "eliminacao" | "anonimizacao_bloqueio_eliminacao"
        ) {
            return Err(laravel::abort_with(
                422,
                "Esta solicitação não é de eliminação ou anonimização.",
            ));
        }

        // Two-person rule (SoD): the staff member who registered the request cannot decide deletion.
        if locked.created_by_user_id == Some(decider_user_id) {
            return Err(laravel::abort_with(
                403,
                "Segregação de funções: quem registrou a solicitação não pode decidir sobre a eliminação.",
            ));
        }

        if locked.status == "identidade_pendente" {
            return Err(laravel::abort_with(
                422,
                "Verifique a identidade do titular antes de decidir sobre a eliminação.",
            ));
        }

        if TERMINAL_STATUSES.contains(&locked.status.as_str()) {
            return Err(laravel::abort_with(
                422,
                "Esta solicitação já foi encerrada e não pode receber nova decisão.",
            ));
        }

        if locked.revision != expected_revision {
            return Err(laravel::abort_with(
                409,
                "A solicitação foi alterada por outro usuário. Recarregue a página antes de continuar.",
            ));
        }

        // Claim the revision FIRST inside the transaction so a concurrent 409 never erases/anonymizes the contact.
        let claimed = tx
            .query(
                "UPDATE data_subject_requests
                 SET status = $4,
                     decided_by_user_id = $5,
                     decided_at = now(),
                     decision_reason_encrypted = COALESCE($6, decision_reason_encrypted),
                     response_text_encrypted = COALESCE($7, response_text_encrypted),
                     revision = revision + 1,
                     updated_at = now()
                 WHERE firm_id = $1 AND id = $2 AND revision = $3",
            )
            .bind(firm_id)
            .bind(request_id)
            .bind(expected_revision)
            .bind(requested_status)
            .bind(decider_user_id)
            .bind(&reason_enc)
            .bind(&response_enc)
            .update()
            .await?;

        if claimed != 1 {
            return Err(laravel::abort_with(
                409,
                "A solicitação foi alterada por outro usuário. Recarregue a página antes de continuar.",
            ));
        }

        let mut final_status = requested_status.to_string();
        let mut erased_completely = false;

        if requested_status != "negada"
            && let Some(contact_id) = locked.contact_id
        {
            erased_completely = crm_retention::request_erasure_in(tx, firm_id, contact_id, decider_user_id).await?;
            if !erased_completely {
                if trimmed_reason.is_empty() {
                    return Err(laravel::abort_with(
                        422,
                        "O titular possui processo ou obrigação legal de retenção; informe o motivo legal para anonimização parcial.",
                    ));
                }
                partial_anonymize_contact_in(tx, firm_id, contact_id, decider_user_id).await?;
                final_status = "negada_parcial".to_string();
            } else {
                final_status = "atendida".to_string();
            }
        }

        if final_status != requested_status {
            tx.query(
                "UPDATE data_subject_requests
                 SET status = $3, updated_at = now()
                 WHERE firm_id = $1 AND id = $2",
            )
            .bind(firm_id)
            .bind(request_id)
            .bind(&final_status)
            .update()
            .await?;
        }

        let event_summary = if erased_completely {
            "Eliminação integral executada."
        } else if final_status == "negada" {
            "Pedido de eliminação recusado com justificativa legal."
        } else {
            "Anonimização parcial executada com retenção justificada."
        };
        record_event_in(
            tx,
            firm_id,
            request_id,
            Some(decider_user_id),
            "staff",
            "deletion_executed",
            Some(&locked.status),
            Some(&final_status),
            Some(event_summary),
        )
        .await?;

        Ok((final_status, erased_completely))
    }))
    .await?;

    record_activity(
        Some(firm_id),
        Some(decider_user_id),
        "lgpd.request.deletion_decided",
        Some("data_subject_request"),
        Some(request_id),
        serde_json::json!({
            "status": final_status,
            "erased_completely": erased_completely,
        }),
    )
    .await?;

    DataSubjectRequest::query()
        .filter(DataSubjectRequest::firm_id.eq(firm_id) & DataSubjectRequest::id.eq(request_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

async fn partial_anonymize_contact_in(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    contact_id: i64,
    actor_user_id: i64,
) -> laravel::Result<()> {
    let previous = enable_crm_erasure_in(tx).await?;
    let now = laravel::now().timestamp();

    // Revoke portal sessions & login tokens without wiping audit log history.
    tx.query(
        "UPDATE portal_sessions
         SET revoked_at = COALESCE(revoked_at, $1),
             ip_address_encrypted = NULL,
             user_agent_encrypted = NULL,
             updated_at = $1
         WHERE firm_id = $2 AND contact_id = $3",
    )
    .bind(now)
    .bind(firm_id)
    .bind(contact_id)
    .update()
    .await?;

    tx.query("DELETE FROM portal_login_tokens WHERE firm_id = $1 AND contact_id = $2")
        .bind(firm_id)
        .bind(contact_id)
        .delete()
        .await?;

    channel_capture::scrub_for_contact_in(tx, firm_id, contact_id).await?;
    channel_capture::mirror_whatsapp_opt_out_tx(tx, firm_id, contact_id, "staff", Some(actor_user_id), now).await?;

    // Revoke active marketing consents (e.g. newsletter) while preserving the consent proof rows.
    let active_marketing = tx
        .query(
            "SELECT DISTINCT ON (purpose, authorized_address)
                    id, purpose, authorized_address, text_version, text_hash
             FROM contact_consents
             WHERE firm_id = $1 AND contact_id = $2
               AND purpose = 'newsletter'
               AND status = 'active'
             ORDER BY purpose, authorized_address, id DESC",
        )
        .bind(firm_id)
        .bind(contact_id)
        .select_as::<ActiveMarketingConsentRow>()
        .await?;

    for grant in active_marketing {
        tx.query(
            "INSERT INTO contact_consents
             (firm_id, contact_id, purpose, status, authorized_address, text_version, text_hash,
              recorded_at, channel, recorded_by_id, revoked_at, grant_id)
             VALUES ($1, $2, $3, 'revoked', $4, $5, $6, $7, 'staff', $8, $7, $9)",
        )
        .bind(firm_id)
        .bind(contact_id)
        .bind(&grant.purpose)
        .bind(&grant.authorized_address)
        .bind(&grant.text_version)
        .bind(&grant.text_hash)
        .bind(now)
        .bind(actor_user_id)
        .bind(grant.id)
        .insert()
        .await?;
    }

    // Electronic signatures (#67, ADR 0068): signer names and e-mails of this contact are scrubbed, the link is cut.
    crate::services::signing::scrub_contact_in(tx, firm_id, contact_id).await?;

    // Expiration and obligation alerts (#68, ADR 0067): the titles, notes and event reasons of this contact's
    // obligations are scrubbed and the link is cut; the obligation rows stay for the firm's own records.
    let scrubbed = laravel::crypt::encrypt_string("[removido]")?;
    tx.query(
        "UPDATE document_obligation_events SET reason_encrypted = NULL
         WHERE firm_id = $1 AND obligation_id IN (SELECT id FROM document_obligations WHERE firm_id = $1 AND contact_id = $2)",
    )
    .bind(firm_id)
    .bind(contact_id)
    .update()
    .await?;

    // Merge-field values stored with generated drafts identify the client: scrub them, keep the generation record.
    tx.query(
        "UPDATE document_generations
         SET values_encrypted = NULL, scrubbed_at = now()
         WHERE firm_id = $1 AND contact_id = $2 AND values_encrypted IS NOT NULL",
    )
    .bind(firm_id)
    .bind(contact_id)
    .update()
    .await?;

    tx.query(
        "UPDATE document_obligations SET title_encrypted = $3, notes_encrypted = NULL, contact_id = NULL, updated_at = now() AT TIME ZONE 'UTC'
         WHERE firm_id = $1 AND contact_id = $2",
    )
    .bind(firm_id)
    .bind(contact_id)
    .bind(scrubbed)
    .update()
    .await?;

    // Scrub optional triage description if not needed, keeping identification for ongoing proceedings.
    tx.query(
        "UPDATE contacts
         SET subject = NULL, description = NULL, updated_at = now() AT TIME ZONE 'UTC'
         WHERE firm_id = $1 AND id = $2 AND anonymized_at IS NULL",
    )
    .bind(firm_id)
    .bind(contact_id)
    .update()
    .await?;

    restore_crm_erasure_in(tx, &previous).await?;

    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "crm.contact.partial_anonymization",
        Some("contact"),
        Some(contact_id),
        serde_json::json!({ "basis": "lgpd_partial_anonymization" }),
    )
    .await?;

    Ok(())
}
