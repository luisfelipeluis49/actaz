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

const TIMELINE_COLUMNS: [&str; 8] = [
    "entry.id",
    "entry.kind",
    "entry.direction",
    "author.name as author",
    "entry.channel",
    "entry.occurred_at",
    "entry.corrects_interaction_id",
    "entry.opportunity_id",
];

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
        .select(TIMELINE_COLUMNS)
        .add_select((
            summary.alias("summary"),
            granted.alias("granted"),
            db::raw!("correction.id IS NOT NULL").alias("corrected"),
        ))
        .order_by(col("entry.occurred_at").desc())
        .order_by(col("entry.id").desc())
        .simple_paginate::<TimelineRow>(20)
        .await?;

    Ok(page.map(timeline_entry))
}

/// Entries the viewer is not granted keep only their metadata (kind, time, author, channel).
fn timeline_entry(row: TimelineRow) -> Value {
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
    let legal_access = can_perform_legal_triage(&ctx).await?;
    let target = InteractionTarget {
        user: &user,
        request: &request,
        firm_id,
        contact_id,
        supervised,
    };
    db::transaction(async |tx| {
        // Serialize entries and corrections with the consent disposition for this contact.
        tx.query("SELECT id FROM contacts WHERE firm_id = $1 AND id = $2 FOR UPDATE")
            .bind(firm_id)
            .bind(contact_id)
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        record_interaction(&target, legal_access).await
    })
    .await?;

    Ok(Redirect::to(format!("/erp/crm/contacts/{contact_id}")))
}

/// Who is recording an interaction on which contact, shared by the steps of [`store`].
struct InteractionTarget<'a> {
    user: &'a User,
    request: &'a Request,
    firm_id: i64,
    contact_id: i64,
    supervised: bool,
}

/// The stored shape of a new entry: copied from the original when correcting, else from the form.
struct InteractionFields {
    kind: String,
    direction: String,
    administrative: bool,
    opportunity_id: Option<i64>,
}

impl InteractionTarget<'_> {
    /// The contact must really be linked to the opportunity (404 otherwise).
    async fn check_opportunity(&self, id: i64) -> laravel::Result<()> {
        Opportunity::query()
            .filter(
                Opportunity::firm_id.eq(self.firm_id)
                    & Opportunity::contact_id.eq(self.contact_id)
                    & Opportunity::id.eq(id),
            )
            .first_or_fail()
            .await?;
        Ok(())
    }

    /// The entry being corrected; without legal access only administrative entries are visible.
    async fn load_original(&self, id: i64, legal_access: bool) -> laravel::Result<InteractionCategory> {
        let mut original = db::table("contact_interactions")
            .select(["id", "kind", "direction", "administrative", "opportunity_id"])
            .filter(
                ContactInteraction::firm_id.eq(self.firm_id)
                    & ContactInteraction::contact_id.eq(self.contact_id)
                    & ContactInteraction::id.eq(id),
            );
        if !legal_access && !self.supervised {
            original = original.filter(ContactInteraction::administrative.eq(true));
        }
        original
            .first::<InteractionCategory>()
            .await?
            .ok_or_else(|| laravel::abort(404))
    }

    /// A supervised assistant may only log entries on an opportunity they assist.
    async fn authorize_assist(
        &self,
        original: Option<&InteractionCategory>,
        linked: Option<i64>,
    ) -> laravel::Result<()> {
        let id = match original {
            Some(original) => original.opportunity_id,
            None => linked,
        }
        .ok_or_else(|| {
            field_error(
                "opportunity_id",
                "Vincule a interação a uma oportunidade em que você atua como assistente.",
            )
        })?;
        let opportunity = crate::services::crm_funnel::lock_opportunity(self.firm_id, id).await?;
        self.user.authorize(OpportunityPolicy::assist, &opportunity).await
    }

    /// A correction copies the original and may only happen once; a new entry comes from the form.
    async fn resolve_fields(
        &self,
        original: Option<InteractionCategory>,
        input: StoreInteractionInput,
        legal_access: bool,
        linked_opportunity: Option<i64>,
    ) -> laravel::Result<InteractionFields> {
        let Some(original) = original else {
            return fields_from_form(input, legal_access, linked_opportunity);
        };
        let already_corrected = ContactInteraction::query()
            .filter(
                ContactInteraction::firm_id.eq(self.firm_id)
                    & ContactInteraction::contact_id.eq(self.contact_id)
                    & ContactInteraction::corrects_interaction_id.eq(original.id),
            )
            .exists()
            .await?;
        if already_corrected {
            return Err(field_error(
                "corrects_interaction_id",
                "Este registro já foi corrigido.",
            ));
        }
        Ok(InteractionFields {
            kind: original.kind,
            direction: original.direction,
            administrative: original.administrative,
            opportunity_id: original.opportunity_id,
        })
    }
}

fn fields_from_form(
    input: StoreInteractionInput,
    legal_access: bool,
    linked_opportunity: Option<i64>,
) -> laravel::Result<InteractionFields> {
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
    Ok(InteractionFields {
        kind,
        direction,
        administrative,
        opportunity_id: linked_opportunity,
    })
}

fn parse_occurred_at(value: &str) -> laravel::Result<Timestamp> {
    let local_time = civil::DateTime::strptime("%Y-%m-%dT%H:%M", value)
        .map_err(|_| field_error("occurred_at", "Informe data e hora válidas."))?;
    Ok(tz::TimeZone::get(TIME_ZONE)?
        .to_ambiguous_timestamp(local_time)
        .unambiguous()
        .map_err(|_| {
            field_error(
                "occurred_at",
                "Escolha um horário que exista e não se repita no fuso de São Paulo.",
            )
        })?)
}

/// Runs inside the contact-locked transaction of [`store`].
async fn record_interaction(target: &InteractionTarget<'_>, mut legal_access: bool) -> laravel::Result<()> {
    let InteractionTargets {
        corrects_interaction_id,
        opportunity_id: linked_opportunity,
    } = target.request.parse()?;
    if let Some(id) = linked_opportunity {
        target.check_opportunity(id).await?;
    }
    let original = match corrects_interaction_id {
        Some(id) => Some(target.load_original(id, legal_access).await?),
        None => None,
    };
    if target.supervised {
        target.authorize_assist(original.as_ref(), linked_opportunity).await?;
        legal_access = true;
    }

    let input: StoreInteractionInput = target.request.validate().await?;
    let occurred_at = parse_occurred_at(&input.occurred_at)?;
    let summary = input.summary.trim().to_owned();
    if summary.is_empty() {
        return Err(field_error("summary", "Informe o resumo da interação."));
    }
    let fields = target
        .resolve_fields(original, input, legal_access, linked_opportunity)
        .await?;

    log_interaction(target, fields, occurred_at, summary, corrects_interaction_id).await
}

async fn log_interaction(
    target: &InteractionTarget<'_>,
    fields: InteractionFields,
    occurred_at: Timestamp,
    summary: String,
    corrects_interaction_id: Option<i64>,
) -> laravel::Result<()> {
    let interaction = create!(ContactInteraction {
        firm_id: target.firm_id,
        contact_id: target.contact_id,
        author_user_id: Some(target.user.id),
        kind: fields.kind,
        direction: fields.direction,
        occurred_at: occurred_at,
        administrative: fields.administrative,
        summary: Some(summary),
        corrects_interaction_id: corrects_interaction_id,
        opportunity_id: fields.opportunity_id,
    })
    .await?;
    ContactInteractionLogged {
        firm_id: target.firm_id,
        actor_user_id: Some(target.user.id),
        contact_id: target.contact_id,
        interaction_id: interaction.id,
        direction: interaction.direction,
        corrects_interaction_id: interaction.corrects_interaction_id,
        opportunity_id: interaction.opportunity_id,
    }
    .dispatch()
    .await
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
