use laravel::auth::Authenticated;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::{Timestamp, civil};
use serde::Serialize;
use serde_json::json;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{SecurityIncident, SecurityIncidentEvent, SecurityIncidentPolicy, User, record_activity};
use crate::services::security_hardening::ensure_policy_row;

#[laravel::input]
#[validate(authenticated)]
pub struct StoreIncidentInput {
    #[validate(required.message("Informe o título do incidente."), max_length(255))]
    pub title: String,
    #[validate(
        required,
        one_of("vazamento", "acesso_indevido", "indisponibilidade", "perda_dispositivo", "outro")
    )]
    pub incident_type: String,
    #[validate(required.message("Informe a data/hora da detecção."))]
    pub detected_at: Timestamp,
    #[validate(required.message("Informe os sistemas afetados."), max_length(2000))]
    pub systems_affected: String,
    #[validate(required.message("Informe as categorias de dados afetadas."), max_length(2000))]
    pub data_categories_affected: String,
    #[validate(min_value(0))]
    pub estimated_subjects_count: Option<i32>,
    #[validate(required, one_of("baixo", "medio", "alto", "critico"))]
    pub severity: String,
    #[serde(default)]
    pub relevant_risk: bool,
    #[validate(required.message("Informe as medidas de contenção."), max_length(5000))]
    pub containment_measures: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateIncidentInput {
    #[validate(required)]
    pub expected_revision: i64,
    #[validate(required, one_of("aberto", "em_contencao", "comunicado_anpd", "encerrado"))]
    pub status: String,
    #[serde(default)]
    pub relevant_risk: bool,
    #[validate(required, max_length(5000))]
    pub containment_measures: String,
    pub anpd_notified_at: Option<Timestamp>,
    pub subjects_notified_at: Option<Timestamp>,
    pub checklist_json: Option<serde_json::Value>,
    #[validate(max_length(500))]
    pub event_note: Option<String>,
}

#[derive(Serialize)]
struct IncidentView {
    id: i64,
    title: String,
    incident_type: String,
    detected_at: Timestamp,
    systems_affected: String,
    data_categories_affected: String,
    estimated_subjects_count: Option<i32>,
    severity: String,
    relevant_risk: bool,
    containment_measures: String,
    status: String,
    anpd_notified_at: Option<Timestamp>,
    subjects_notified_at: Option<Timestamp>,
    anpd_deadline_at: Option<Timestamp>,
    anpd_overdue: bool,
    checklist_json: serde_json::Value,
    revision: i64,
    created_at: Timestamp,
}

#[derive(Serialize)]
struct IncidentEventView {
    id: i64,
    actor_name: Option<String>,
    event_type: String,
    summary: Option<String>,
    created_at: Timestamp,
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(SecurityIncidentPolicy::view_any, ctx.firm.id).await?;
    let policy = ensure_policy_row(ctx.firm.id).await?;

    let rows = SecurityIncident::query()
        .filter(SecurityIncident::firm_id.eq(ctx.firm.id))
        .order_by(SecurityIncident::detected_at.desc())
        .order_by(SecurityIncident::id.desc())
        .limit(100)
        .get()
        .await?;

    let now_secs = laravel::now().timestamp().as_second();
    let incidents: Vec<IncidentView> = rows.into_iter().map(|inc| to_view(inc, now_secs)).collect();

    Ok(inertia::render(
        "Erp/Adm/Incidents",
        props! {
            firm => ctx.firm,
            incidents => incidents,
            anpd_deadline_text => policy.anpd_notification_deadline_text,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<StoreIncidentInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(SecurityIncidentPolicy::manage, ctx.firm.id).await?;

    let now = laravel::now().timestamp();
    let anpd_deadline_at = if input.relevant_risk {
        Some(add_business_days(input.detected_at, 3))
    } else {
        None
    };
    let checklist = json!({
        "containment_started": true,
        "impact_assessed": false,
        "dpo_consulted": false,
        "anpd_communicated": false,
        "subjects_communicated": false,
    });

    let incident = db::transaction(async |_| {
        let inc = create!(SecurityIncident {
            firm_id: ctx.firm.id,
            reported_by_user_id: Some(user.id),
            title: input.title.trim().to_string(),
            incident_type: input.incident_type,
            detected_at: input.detected_at,
            systems_affected: input.systems_affected.trim().to_string(),
            data_categories_affected: input.data_categories_affected.trim().to_string(),
            estimated_subjects_count: input.estimated_subjects_count,
            severity: input.severity,
            relevant_risk: input.relevant_risk,
            containment_measures_encrypted: input.containment_measures.trim().to_string(),
            status: "aberto".to_string(),
            anpd_deadline_at: anpd_deadline_at,
            checklist_json: checklist,
            revision: 1,
            created_at: now,
            updated_at: now,
        })
        .await?;

        create!(SecurityIncidentEvent {
            firm_id: ctx.firm.id,
            incident_id: inc.id,
            actor_user_id: Some(user.id),
            event_type: "created".to_string(),
            summary_encrypted: Some(format!("Incidente registrado: {}", inc.title)),
            created_at: now,
        })
        .await?;

        record_activity(
            Some(ctx.firm.id),
            Some(user.id),
            "security_incident.created",
            Some("SecurityIncident"),
            Some(inc.id),
            json!({ "severity": inc.severity, "relevant_risk": inc.relevant_risk }),
        )
        .await?;

        Ok(inc)
    })
    .await?;

    Ok(Redirect::to(format!("/adm/incidentes/{}", incident.id)).with("status", "Incidente de segurança registrado."))
}

pub async fn show(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(SecurityIncidentPolicy::view_any, ctx.firm.id).await?;
    let policy = ensure_policy_row(ctx.firm.id).await?;

    let Some(inc) = SecurityIncident::query()
        .filter(SecurityIncident::firm_id.eq(ctx.firm.id) & SecurityIncident::id.eq(id))
        .first()
        .await?
    else {
        return Err(laravel::abort(404));
    };

    let event_rows = SecurityIncidentEvent::query()
        .filter(SecurityIncidentEvent::firm_id.eq(ctx.firm.id) & SecurityIncidentEvent::incident_id.eq(inc.id))
        .order_by(SecurityIncidentEvent::id.desc())
        .limit(100)
        .get()
        .await?;

    let mut events = Vec::with_capacity(event_rows.len());
    for ev in event_rows {
        let actor_name = match ev.actor_user_id {
            Some(uid) => User::find(uid).await?.map(|u| u.name),
            None => ev.actor_pseudonym,
        };
        events.push(IncidentEventView {
            id: ev.id,
            actor_name,
            event_type: ev.event_type,
            summary: ev.summary_encrypted.map(|e| e.as_str().to_string()),
            created_at: ev.created_at,
        });
    }

    let now_secs = laravel::now().timestamp().as_second();
    Ok(inertia::render(
        "Erp/Adm/IncidentShow",
        props! {
            firm => ctx.firm,
            incident => to_view(inc, now_secs),
            events => events,
            anpd_deadline_text => policy.anpd_notification_deadline_text,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<UpdateIncidentInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(SecurityIncidentPolicy::manage, ctx.firm.id).await?;

    let now = laravel::now().timestamp();
    db::transaction(async |_| {
        let Some(mut locked) = SecurityIncident::query()
            .filter(SecurityIncident::firm_id.eq(ctx.firm.id) & SecurityIncident::id.eq(id))
            .lock_for_update()
            .first()
            .await?
        else {
            return Err(laravel::abort(404));
        };
        if locked.revision != input.expected_revision {
            return Err(laravel::abort_with(
                409,
                "O incidente foi atualizado por outro usuário. Recarregue a página.",
            ));
        }

        let prev_status = locked.status.clone();
        let next_deadline = if input.relevant_risk {
            locked
                .anpd_deadline_at
                .or_else(|| Some(add_business_days(locked.detected_at, 3)))
        } else {
            None
        };
        let next_checklist = input.checklist_json.unwrap_or_else(|| locked.checklist_json.clone());
        let next_rev = locked.revision + 1;

        update!(locked {
            status: input.status.clone(),
            relevant_risk: input.relevant_risk,
            containment_measures_encrypted: input.containment_measures.trim().to_string(),
            anpd_notified_at: input.anpd_notified_at,
            subjects_notified_at: input.subjects_notified_at,
            anpd_deadline_at: next_deadline,
            checklist_json: next_checklist,
            revision: next_rev,
            updated_at: now,
        })
        .await?;

        let summary = input
            .event_note
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("Status: {} -> {}", prev_status, input.status));

        create!(SecurityIncidentEvent {
            firm_id: ctx.firm.id,
            incident_id: locked.id,
            actor_user_id: Some(user.id),
            event_type: "updated".to_string(),
            summary_encrypted: Some(summary),
            created_at: now,
        })
        .await?;

        record_activity(
            Some(ctx.firm.id),
            Some(user.id),
            "security_incident.updated",
            Some("SecurityIncident"),
            Some(locked.id),
            json!({ "from": prev_status, "to": locked.status }),
        )
        .await?;

        Ok(())
    })
    .await?;

    Ok(Redirect::to(format!("/adm/incidentes/{id}")).with("status", "Incidente atualizado."))
}

fn to_view(inc: SecurityIncident, now_secs: i64) -> IncidentView {
    let anpd_overdue = inc.relevant_risk
        && inc.anpd_notified_at.is_none()
        && inc.anpd_deadline_at.is_some_and(|d| d.as_second() < now_secs);
    IncidentView {
        id: inc.id,
        title: inc.title,
        incident_type: inc.incident_type,
        detected_at: inc.detected_at,
        systems_affected: inc.systems_affected,
        data_categories_affected: inc.data_categories_affected,
        estimated_subjects_count: inc.estimated_subjects_count,
        severity: inc.severity,
        relevant_risk: inc.relevant_risk,
        containment_measures: inc.containment_measures_encrypted.as_str().to_string(),
        status: inc.status,
        anpd_notified_at: inc.anpd_notified_at,
        subjects_notified_at: inc.subjects_notified_at,
        anpd_deadline_at: inc.anpd_deadline_at,
        anpd_overdue,
        checklist_json: inc.checklist_json,
        revision: inc.revision,
        created_at: inc.created_at,
    }
}

fn add_business_days(start: Timestamp, days: u32) -> Timestamp {
    let mut dt = start.in_tz("America/Sao_Paulo").unwrap_or_else(|_| laravel::now());
    let mut added = 0u32;
    while added < days {
        if let Ok(next_date) = dt.date().tomorrow() {
            let weekday = next_date.weekday();
            dt = next_date
                .at(dt.time().hour(), dt.time().minute(), dt.time().second(), 0)
                .in_tz("America/Sao_Paulo")
                .unwrap_or(dt);
            if weekday != civil::Weekday::Saturday && weekday != civil::Weekday::Sunday {
                added += 1;
            }
        } else {
            break;
        }
    }
    dt.timestamp()
}
