//! Entries of a contact's timeline: who may record one, the rules it must pass, and its creation. The contact page and
//! the assistant both use it.

use laravel::db;
use laravel::model::create;
use laravel::prelude::*;
use laravel::time::{Timestamp, civil, tz};

use crate::events::ContactInteractionLogged;
use crate::models::User;
use crate::models::contact::{can_perform_legal_triage, find_contact};
use crate::models::contact_interaction::{ContactInteraction, ContactInteractionPolicy};
use crate::models::firm_context::FirmContext;
use crate::models::opportunity::{Opportunity, OpportunityPolicy};
use crate::services::crm_funnel::lock_opportunity;
use crate::support::lenient_encrypted::NotThePlaceholder;
use crate::support::local_time::TIMEZONE;
use crate::support::validation::field_error;

#[laravel::input]
#[validate(authenticated)]
pub struct StoreInteractionInput {
    #[validate(one_of(["ligacao", "email", "reuniao", "whatsapp", "nota", "agendamento", "documentos"])
        .message("Selecione um tipo de interação válido."))]
    pub kind: Option<String>,
    #[validate(one_of(["entrada", "saida", "interna"]).message("Selecione uma direção válida."))]
    pub direction: Option<String>,
    #[validate(date_format("%Y-%m-%dT%H:%M").message("Informe a data e a hora da interação."))]
    pub occurred_at: String,
    #[validate(required.message("Informe o resumo da interação."), max_length(2000).message("Use até :max caracteres."), NotThePlaceholder)]
    pub summary: String,
    #[serde(default)]
    pub for_scheduling: bool,
    pub opportunity_id: Option<i64>,
}

/// Serializes entries and corrections with the consent disposition and the erasure of this contact.
pub async fn lock_contact(tx: &mut db::Transaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    tx.query("SELECT id FROM contacts WHERE firm_id = $1 AND id = $2 FOR UPDATE")
        .bind(firm_id)
        .bind(contact_id)
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    Ok(())
}

/// Every rule a new entry must pass, beyond the form's own field rules, when it corrects nothing and is linked to no
/// opportunity. The assistant asks it before proposing one (#393), so nobody approves an entry that would be refused.
pub async fn check_new(
    user: &User,
    firm_id: i64,
    contact_id: i64,
    input: StoreInteractionInput,
) -> laravel::Result<()> {
    let ctx = FirmContext::resolve_in_firm(user, firm_id).await?;
    let target = InteractionTarget::authorize(user, &ctx, contact_id).await?;
    target.new_entry(input).await?;
    Ok(())
}

/// Checks and records such an entry as `user` and returns its id. Runs in a transaction that holds [`lock_contact`].
pub async fn create_for(
    user: &User,
    firm_id: i64,
    contact_id: i64,
    input: StoreInteractionInput,
) -> laravel::Result<i64> {
    let ctx = FirmContext::resolve_in_firm(user, firm_id).await?;
    let target = InteractionTarget::authorize(user, &ctx, contact_id).await?;
    let entry = target.new_entry(input).await?;
    log_interaction(&target, entry, None).await
}

/// Who is recording an interaction on which contact, and what they may record.
pub struct InteractionTarget<'a> {
    user: &'a User,
    firm_id: i64,
    contact_id: i64,
    supervised: bool,
    legal_access: bool,
}

/// An entry that passed every rule, ready to be stored.
pub struct CheckedInteraction {
    fields: InteractionFields,
    occurred_at: Timestamp,
    summary: String,
}

/// The stored shape of a new entry: copied from the original when correcting, else from the form.
struct InteractionFields {
    kind: String,
    direction: String,
    administrative: bool,
    opportunity_id: Option<i64>,
}

#[derive(db::FromRow)]
pub struct InteractionCategory {
    id: i64,
    kind: String,
    direction: String,
    administrative: bool,
    opportunity_id: Option<i64>,
}

impl<'a> InteractionTarget<'a> {
    /// The contact must be the firm's (404) and the user must manage contacts. A supervised user is limited to the
    /// opportunities they assist instead ([`InteractionTarget::authorize_assist`]), and there sees every kind of entry.
    pub async fn authorize(user: &'a User, ctx: &FirmContext, contact_id: i64) -> laravel::Result<Self> {
        let firm_id = ctx.firm.id;
        find_contact(firm_id, contact_id).await?;
        let supervised = ctx.membership.supervision_kind.is_some();
        if !supervised {
            user.authorize(ContactInteractionPolicy::create, firm_id).await?;
        }
        Ok(Self {
            user,
            firm_id,
            contact_id,
            supervised,
            legal_access: supervised || can_perform_legal_triage(ctx).await?,
        })
    }

    /// The contact must really be linked to the opportunity (404 otherwise).
    pub async fn check_opportunity(&self, id: i64) -> laravel::Result<()> {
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
    pub async fn load_original(&self, id: i64) -> laravel::Result<InteractionCategory> {
        let mut original = db::table("contact_interactions")
            .select(["id", "kind", "direction", "administrative", "opportunity_id"])
            .filter(
                ContactInteraction::firm_id.eq(self.firm_id)
                    & ContactInteraction::contact_id.eq(self.contact_id)
                    & ContactInteraction::id.eq(id),
            );
        if !self.legal_access {
            original = original.filter(ContactInteraction::administrative.eq(true));
        }
        original
            .first::<InteractionCategory>()
            .await?
            .ok_or_else(|| laravel::abort(404))
    }

    /// A supervised assistant may only log entries on an opportunity they assist.
    pub async fn authorize_assist(
        &self,
        original: Option<&InteractionCategory>,
        linked: Option<i64>,
    ) -> laravel::Result<()> {
        if !self.supervised {
            return Ok(());
        }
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
        let opportunity = lock_opportunity(self.firm_id, id).await?;
        self.user.authorize(OpportunityPolicy::assist, &opportunity).await
    }

    /// A new entry with the same rules as the contact page's form.
    async fn new_entry(&self, input: StoreInteractionInput) -> laravel::Result<CheckedInteraction> {
        self.authorize_assist(None, None).await?;
        self.check(None, input, None).await
    }

    pub async fn check(
        &self,
        original: Option<InteractionCategory>,
        input: StoreInteractionInput,
        linked_opportunity: Option<i64>,
    ) -> laravel::Result<CheckedInteraction> {
        let occurred_at = parse_occurred_at(&input.occurred_at)?;
        let summary = input.summary.trim().to_owned();
        if summary.is_empty() {
            return Err(field_error("summary", "Informe o resumo da interação."));
        }
        let fields = self.resolve_fields(original, input, linked_opportunity).await?;
        Ok(CheckedInteraction {
            fields,
            occurred_at,
            summary,
        })
    }

    /// A correction copies the original and may only happen once; a new entry comes from the form.
    async fn resolve_fields(
        &self,
        original: Option<InteractionCategory>,
        input: StoreInteractionInput,
        linked_opportunity: Option<i64>,
    ) -> laravel::Result<InteractionFields> {
        let Some(original) = original else {
            return fields_from_form(input, self.legal_access, linked_opportunity);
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
    tz::TimeZone::get(TIMEZONE)?
        .to_ambiguous_timestamp(local_time)
        .unambiguous()
        .map_err(|_| {
            field_error(
                "occurred_at",
                "Escolha um horário que exista e não se repita no fuso de São Paulo.",
            )
        })
}

/// Stores the entry and announces it.
pub async fn log_interaction(
    target: &InteractionTarget<'_>,
    entry: CheckedInteraction,
    corrects_interaction_id: Option<i64>,
) -> laravel::Result<i64> {
    let CheckedInteraction {
        fields,
        occurred_at,
        summary,
    } = entry;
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
    .await?;
    Ok(interaction.id)
}
