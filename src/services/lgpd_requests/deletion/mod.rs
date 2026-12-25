use laravel::db::{self, FromRow};
use laravel::time::civil::Date;
use serde::Serialize;

use crate::services::retention;

pub mod duties;
mod execute;
mod partial;

pub use execute::{DecisionTexts, execute_deletion_decision};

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
pub(super) struct LockedRequestRow {
    contact_id: Option<i64>,
    request_type: String,
    status: String,
    created_by_user_id: Option<i64>,
    revision: i64,
}

#[derive(FromRow)]
pub(super) struct ActiveMarketingConsentRow {
    id: i64,
    purpose: String,
    authorized_address: String,
    text_version: String,
    text_hash: String,
}

async fn load_retention_counts(firm_id: i64, contact_id: i64) -> laravel::Result<ContactRetentionCounts> {
    let finals = retention::FINAL_STATUSES;
    db::query!(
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
    .ok_or_else(|| laravel::abort(404))
}

pub async fn preview_deletion_decision(firm_id: i64, contact_id: i64) -> laravel::Result<DeletionPreview> {
    let counts = load_retention_counts(firm_id, contact_id).await?;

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

    let mut categories = crm_and_consent_items(&counts, can_erase_completely);
    categories.extend(channel_and_portal_items(&counts, can_erase_completely));
    categories.extend(retained_items(&counts, finance_retained));
    categories.extend(document_requirement_items(&counts, can_erase_completely));

    Ok(DeletionPreview {
        can_erase_completely,
        requires_partial_anonymization: !can_erase_completely,
        categories,
    })
}

fn crm_and_consent_items(counts: &ContactRetentionCounts, can_erase_completely: bool) -> Vec<DeletionCategoryItem> {
    vec![
        crm_contact_item(counts, can_erase_completely),
        consents_item(counts, can_erase_completely),
    ]
}

fn crm_contact_item(counts: &ContactRetentionCounts, can_erase_completely: bool) -> DeletionCategoryItem {
    if can_erase_completely {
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
    }
}

fn consents_item(counts: &ContactRetentionCounts, can_erase_completely: bool) -> DeletionCategoryItem {
    if can_erase_completely {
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
    }
}

fn channel_and_portal_items(counts: &ContactRetentionCounts, can_erase_completely: bool) -> Vec<DeletionCategoryItem> {
    let whatsapp = DeletionCategoryItem {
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
    };

    let channel_capture = DeletionCategoryItem {
        category: "channel_capture",
        label: "Entradas de captura multicanal",
        action: "delete",
        action_label: "Eliminar",
        legal_basis: None,
        retained_until: None,
        count: counts.capture_entries_count,
    };

    vec![whatsapp, channel_capture, portal_item(counts, can_erase_completely)]
}

fn portal_item(counts: &ContactRetentionCounts, can_erase_completely: bool) -> DeletionCategoryItem {
    DeletionCategoryItem {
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
    }
}

fn retained_items(counts: &ContactRetentionCounts, finance_retained: bool) -> Vec<DeletionCategoryItem> {
    let mut items = Vec::new();
    if counts.legal_cases_count > 0 || counts.domicilio_count > 0 {
        items.push(DeletionCategoryItem {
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
        items.push(DeletionCategoryItem {
            category: "finance",
            label: "Registros financeiros e fiscais",
            action: "retain",
            action_label: "Manter",
            legal_basis: Some("Obrigação legal, fiscal e contábil (LGPD art. 16 I)"),
            retained_until: counts.finance_retention_until,
            count: counts.finance_links_count,
        });
    }
    items
}

fn document_requirement_items(
    counts: &ContactRetentionCounts,
    can_erase_completely: bool,
) -> Vec<DeletionCategoryItem> {
    if counts.document_requirements_count == 0 {
        return Vec::new();
    }
    vec![DeletionCategoryItem {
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
    }]
}
