use laravel::auth::Authenticated;
use laravel::crypt::Encrypted;
use laravel::db::{self, col};
use laravel::model::create;
use laravel::pagination::SimplePaginator;
use laravel::prelude::*;
use laravel::time::{Timestamp, civil, tz};
use laravel::validation::InvalidInput;
use serde_json::{Value, json};

use super::contacts::{can_perform_legal_triage, find_contact};
use crate::events::ContactInteractionLogged;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::User;
use crate::models::contact_interaction::{ContactInteraction, ContactInteractionPolicy};
use crate::models::opportunity::{Opportunity, OpportunityPolicy};

const TIME_ZONE: &str = "America/Sao_Paulo";

#[laravel::input]
#[validate(authenticated)]
pub struct StoreInteractionInput {
    #[validate(one_of("ligacao", "email", "reuniao", "whatsapp", "nota", "agendamento", "documentos")
        .message("Selecione um tipo de interação válido."))]
    pub kind: Option<String>,
    #[validate(one_of("entrada", "saida", "interna").message("Selecione uma direção válida."))]
    pub direction: Option<String>,
    #[validate(date_format("%Y-%m-%dT%H:%M").message("Informe a data e a hora da interação."))]
    pub occurred_at: String,
    #[validate(required.message("Informe o resumo da interação."), max_length(2000).message("Use até :max caracteres."))]
    pub summary: String,
    #[serde(default)]
    pub for_scheduling: bool,
    pub opportunity_id: Option<i64>,
}

/// Record references read before validation, so unknown or foreign ids answer 404 first (AGENTS.md §5.1).
#[laravel::input]
#[validate(authenticated)]
struct InteractionTargets {
    corrects_interaction_id: Option<i64>,
    opportunity_id: Option<i64>,
}

#[derive(db::FromRow)]
struct TimelineRow {
    id: i64,
    kind: String,
    direction: String,
    author: Option<String>,
    channel: Option<String>,
    occurred_at: Timestamp,
    summary: Option<Encrypted<String>>,
    granted: bool,
    corrects_interaction_id: Option<i64>,
    corrected: bool,
    opportunity_id: Option<i64>,
}

pub(super) async fn timeline(
    firm_id: i64,
    contact_id: i64,
    legal_access: bool,
    member_id: i64,
) -> laravel::Result<SimplePaginator<Value>> {
    let granted = db::raw!(
        "({legal_access} OR entry.administrative OR EXISTS (
        SELECT 1 FROM opportunities AS opportunity WHERE opportunity.firm_id = entry.firm_id
            AND opportunity.id = entry.opportunity_id AND opportunity.assistant_membership_id = {member_id}))"
    );
    let summary = db::raw!("CASE WHEN ({legal_access} OR entry.administrative OR EXISTS (
        SELECT 1 FROM opportunities AS opportunity WHERE opportunity.firm_id = entry.firm_id
            AND opportunity.id = entry.opportunity_id AND opportunity.assistant_membership_id = {member_id})) THEN entry.summary END");
    let page = db::table("contact_interactions as entry")
        .left_join("users as author", col("author.id").eq(col("entry.author_user_id")))
        .left_join(
            "contact_interactions as correction",
            col("correction.firm_id").eq(col("entry.firm_id"))
                & col("correction.contact_id").eq(col("entry.contact_id"))
                & col("correction.corrects_interaction_id").eq(col("entry.id")),
        )
        .filter(col("entry.firm_id").eq(firm_id) & col("entry.contact_id").eq(contact_id))
        .select([
            "entry.id",
            "entry.kind",
            "entry.direction",
            "author.name as author",
            "entry.channel",
            "entry.occurred_at",
            "entry.corrects_interaction_id",
            "entry.opportunity_id",
        ])
        .add_select((
            summary.alias("summary"),
            granted.alias("granted"),
            db::raw!("correction.id IS NOT NULL").alias("corrected"),
        ))
        .order_by(col("entry.occurred_at").desc())
        .order_by(col("entry.id").desc())
        .simple_paginate::<TimelineRow>(20)
        .await?;

    Ok(page.map(|row| {
        if !row.granted {
            let mut metadata = json!({ "kind": row.kind, "occurred_at": row.occurred_at, "author": row.author });
            if let Some(channel) = row.channel {
                metadata["channel"] = json!(channel);
            }
            return metadata;
        }
        json!({
            "id": row.id,
            "kind": row.kind,
            "direction": row.direction,
            "occurred_at": row.occurred_at,
            "channel": row.channel, "author": row.author,
            "summary": row.summary.as_deref(),
            "corrects_interaction_id": row.corrects_interaction_id,
            "corrected": row.corrected,
            "opportunity_id": row.opportunity_id,
        })
    }))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(contact_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    find_contact(firm_id, contact_id).await?;
    let supervised = ctx.membership.supervision_kind.is_some();
    if !supervised {
        user.authorize(ContactInteractionPolicy::create, firm_id).await?;
    }
    let mut legal_access = can_perform_legal_triage(&ctx).await?;
    db::transaction(async |tx| {
        // Serialize entries and corrections with the consent disposition for this contact.
        tx.query("SELECT id FROM contacts WHERE firm_id = $1 AND id = $2 FOR UPDATE")
            .bind(firm_id)
            .bind(contact_id)
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;

        let scope = ContactInteraction::firm_id.eq(firm_id) & ContactInteraction::contact_id.eq(contact_id);
        let InteractionTargets {
            corrects_interaction_id,
            opportunity_id: linked_opportunity,
        } = request.parse()?;
        if let Some(id) = linked_opportunity {
            Opportunity::query()
                .filter(
                    Opportunity::firm_id.eq(firm_id) & Opportunity::contact_id.eq(contact_id) & Opportunity::id.eq(id),
                )
                .first_or_fail()
                .await?;
        }
        let original = if let Some(original_id) = corrects_interaction_id {
            let mut original = db::table("contact_interactions")
                .select(["id", "kind", "direction", "administrative", "opportunity_id"])
                .filter(scope.clone() & ContactInteraction::id.eq(original_id));
            if !legal_access && !supervised {
                original = original.filter(ContactInteraction::administrative.eq(true));
            }
            Some(
                original
                    .first::<InteractionCategory>()
                    .await?
                    .ok_or_else(|| laravel::abort(404))?,
            )
        } else {
            None
        };

        if supervised {
            let id = match &original {
                Some(original) => original.opportunity_id,
                None => linked_opportunity,
            }
            .ok_or_else(|| {
                field_error(
                    "opportunity_id",
                    "Vincule a interação a uma oportunidade em que você atua como assistente.",
                )
            })?;
            let opportunity = crate::services::crm_funnel::lock_opportunity(firm_id, id).await?;
            user.authorize(OpportunityPolicy::assist, &opportunity).await?;
            legal_access = true;
        }

        let input: StoreInteractionInput = request.validate().await?;
        let local_time = civil::DateTime::strptime("%Y-%m-%dT%H:%M", &input.occurred_at)
            .map_err(|_| field_error("occurred_at", "Informe data e hora válidas."))?;
        let occurred_at = tz::TimeZone::get(TIME_ZONE)?
            .to_ambiguous_timestamp(local_time)
            .unambiguous()
            .map_err(|_| {
                field_error(
                    "occurred_at",
                    "Escolha um horário que exista e não se repita no fuso de São Paulo.",
                )
            })?;
        let summary = input.summary.trim();
        if summary.is_empty() {
            return Err(field_error("summary", "Informe o resumo da interação."));
        }

        let (kind, direction, administrative, opportunity_id) = if let Some(original) = original {
            if ContactInteraction::query()
                .filter(scope & ContactInteraction::corrects_interaction_id.eq(original.id))
                .exists()
                .await?
            {
                return Err(field_error(
                    "corrects_interaction_id",
                    "Este registro já foi corrigido.",
                ));
            }
            (
                original.kind,
                original.direction,
                original.administrative,
                original.opportunity_id,
            )
        } else {
            let kind = input
                .kind
                .ok_or_else(|| field_error("kind", "Selecione o tipo de interação."))?;
            let direction = input
                .direction
                .ok_or_else(|| field_error("direction", "Selecione a direção."))?;
            let administrative = matches!(kind.as_str(), "agendamento" | "documentos")
                || (matches!(kind.as_str(), "ligacao" | "email") && direction == "saida" && input.for_scheduling);
            if !legal_access && !administrative {
                return Err(field_error("kind", "Registre apenas interações administrativas."));
            }
            (kind, direction, administrative, linked_opportunity)
        };

        let interaction = create!(ContactInteraction {
            firm_id: firm_id,
            contact_id: contact_id,
            author_user_id: Some(user.id),
            kind: kind,
            direction: direction,
            occurred_at: occurred_at,
            administrative: administrative,
            summary: Some(summary.to_owned()),
            corrects_interaction_id: corrects_interaction_id,
            opportunity_id: opportunity_id,
        })
        .await?;
        ContactInteractionLogged {
            firm_id,
            actor_user_id: Some(user.id),
            contact_id,
            interaction_id: interaction.id,
            direction: interaction.direction,
            corrects_interaction_id: interaction.corrects_interaction_id,
            opportunity_id: interaction.opportunity_id,
        }
        .dispatch()
        .await
    })
    .await?;

    Ok(Redirect::to(format!("/erp/crm/contacts/{contact_id}")))
}

#[derive(db::FromRow)]
struct InteractionCategory {
    id: i64,
    kind: String,
    direction: String,
    administrative: bool,
    opportunity_id: Option<i64>,
}

fn field_error(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field, message);
    errors.into()
}
