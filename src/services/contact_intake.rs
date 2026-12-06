use std::sync::OnceLock;

use laravel::auth::Authorizable;
use laravel::db;
use laravel::http::Request;
use laravel::model::create;
use laravel::validation::InvalidInput;
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::events::{ContactCreated, ContactInteractionLogged};
use crate::models::contact_consent::{ConsentPurpose, ContactConsent, ContactConsentPolicy, normalize_email};
use crate::models::contact_interaction::ContactInteraction;
use crate::models::{Contact, Firm, User, record_activity};
use crate::services::crm_funnel;
use crate::support::br_phone::normalize_phone;
use crate::support::i18n::SITE_INTAKE_UNAVAILABLE_PT_BR;

#[derive(Deserialize)]
struct ConsentTexts {
    version: String,
    service_sensitive_data: String,
    newsletter: String,
}

fn consent_texts() -> &'static ConsentTexts {
    static TEXTS: OnceLock<ConsentTexts> = OnceLock::new();
    TEXTS.get_or_init(|| {
        serde_json::from_str(include_str!("../../resources/consent/2026-12-04.v1.json"))
            .expect("the bundled consent text must be valid")
    })
}

pub struct ConsentChoices {
    pub sensitive_data: bool,
    pub newsletter: bool,
    pub text_version: Option<String>,
}

impl ConsentChoices {
    pub fn validate(&self) -> laravel::Result<()> {
        if (self.sensitive_data || self.newsletter)
            && self.text_version.as_deref() != Some(consent_texts().version.as_str())
        {
            let mut errors = InvalidInput::new();
            errors.add(
                "consent_text_version",
                "Atualize a página e confira o novo texto de autorização antes de enviar.",
            );
            return Err(errors.into());
        }
        Ok(())
    }
}

pub struct IntakeChannel {
    pub name: String,
    ip_address: Option<String>,
    user_agent: Option<String>,
    actor_id: Option<i64>,
}

impl IntakeChannel {
    pub fn web(source: &str, request: &Request) -> Self {
        Self {
            name: source.to_owned(),
            ip_address: Some(request.ip().to_string()),
            user_agent: request.header("user-agent").map(str::to_owned),
            actor_id: None,
        }
    }

    pub fn staff(channel: String, user_id: i64) -> Self {
        Self {
            name: channel,
            ip_address: None,
            user_agent: None,
            actor_id: Some(user_id),
        }
    }

    pub fn whatsapp() -> Self {
        Self {
            name: "whatsapp".to_owned(),
            ip_address: None,
            user_agent: None,
            actor_id: None,
        }
    }
}

pub struct LeadIntake {
    pub practice_area: Option<String>,
    pub name: String,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub subject: Option<String>,
    pub description: Option<String>,
    pub privacy_acknowledged: bool,
    pub consents: ConsentChoices,
}

pub async fn record(firm_id: i64, channel: IntakeChannel, intake: LeadIntake) -> laravel::Result<Contact> {
    intake.consents.validate()?;
    let authorized_address = intake.email.as_deref().and_then(normalize_email);
    let practice_area = intake.practice_area.clone().unwrap_or_else(|| "outro".to_owned());
    if !crate::models::opportunity::PRACTICE_AREAS.contains(&practice_area.as_str()) {
        return Err(crm_funnel::field_error(
            "practice_area",
            "Selecione uma área do assunto válida.",
        ));
    }
    let now = laravel::now();
    let requested_on = super::follow_ups::sao_paulo_date(now.timestamp())?;
    db::transaction(async |tx| {
        crm_funnel::lock_funnel(tx, firm_id).await?;
        if channel.actor_id.is_none() && (intake.consents.sensitive_data || intake.consents.newsletter) {
            // A settings change may have removed the channel after this request passed the gate.
            let firm = Firm::find_or_fail(firm_id).await?;
            let has_configured_contact = firm
                .public_site_identity
                .as_ref()
                .is_some_and(|identity| identity.revocation_email.is_some() || identity.revocation_phone.is_some());
            if !has_configured_contact && firm.legacy_revocation_contact().is_none() {
                return Err(laravel::abort_with(403, SITE_INTAKE_UNAVAILABLE_PT_BR));
            }
        }
        let source = if channel.actor_id.is_some() {
            "manual"
        } else {
            &channel.name
        };
        let duplicate = find_duplicate(tx, firm_id, &intake).await?;
        let contact = if let Some((contact_id, matched_by)) = duplicate {
            let contact = Contact::query()
                .filter(Contact::firm_id.eq(firm_id) & Contact::id.eq(contact_id))
                .first_or_fail()
                .await?;
            if let Some(user_id) = channel.actor_id {
                tx.query("SELECT id FROM firm_user WHERE firm_id = $1 AND user_id = $2 AND active FOR KEY SHARE")
                    .bind(firm_id)
                    .bind(user_id)
                    .scalar::<i64>()
                    .await?
                    .ok_or_else(|| laravel::abort(403))?;
            }
            let opportunity_id = tx
                .query(
                    "SELECT o.id FROM opportunities o
                 WHERE o.firm_id = $1 AND o.contact_id = $2 AND o.status = 'open'
                 ORDER BY COALESCE((SELECT max(i.occurred_at) FROM contact_interactions i
                      WHERE i.firm_id = o.firm_id AND i.opportunity_id = o.id), o.created_at) DESC, o.id
                 LIMIT 1 FOR UPDATE",
                )
                .bind(firm_id)
                .bind(contact_id)
                .scalar::<i64>()
                .await?
                .ok_or_else(|| laravel::abort(404))?;
            let interaction = create!(ContactInteraction {
                firm_id: firm_id,
                contact_id: contact_id,
                opportunity_id: Some(opportunity_id),
                author_user_id: channel.actor_id,
                channel: Some(channel.name.clone()),
                kind: "nota",
                direction: "entrada",
                occurred_at: now.clone(),
                summary: match (intake.subject, intake.description) {
                    (Some(subject), Some(description)) => Some(format!("{subject}\n\n{description}")),
                    (subject, description) => subject.or(description),
                },
            })
            .await?;
            ContactInteractionLogged {
                firm_id,
                actor_user_id: channel.actor_id,
                contact_id,
                interaction_id: interaction.id,
                direction: interaction.direction,
                corrects_interaction_id: None,
                opportunity_id: Some(opportunity_id),
            }
            .dispatch()
            .await?;
            record_activity(
                Some(firm_id),
                channel.actor_id,
                "crm.contact.duplicate_attached",
                Some("contact"),
                Some(contact_id),
                json!({
                    "contact_id": contact_id, "opportunity_id": opportunity_id,
                    "interaction_id": interaction.id, "matched_by": matched_by,
                }),
            )
            .await?;
            contact
        } else {
            let contact = create!(Contact {
                firm_id: firm_id,
                contact_type: "lead",
                is_company: false,
                status: "new",
                source: source,
                name: intake.name,
                email: intake.email,
                phone: intake.phone,
                subject: intake.subject,
                description: intake.description,
                privacy_acknowledged_at: intake.privacy_acknowledged.then_some(now.clone()),
                legal_basis: Some("lgpd_7_v".to_owned()),
            })
            .await?;

            // ADR 0023 lock order: firm, contact, membership, opportunity, then follow-ups.
            crm_funnel::create_initial_opportunity(
                tx,
                firm_id,
                contact.id,
                requested_on,
                channel.actor_id,
                &practice_area,
            )
            .await?;
            contact
        };

        for (purpose, opted_in) in [
            (ConsentPurpose::ServiceSensitiveData, intake.consents.sensitive_data),
            (ConsentPurpose::Newsletter, intake.consents.newsletter),
        ] {
            if !opted_in {
                continue;
            }
            let texts = consent_texts();
            let text = match purpose {
                ConsentPurpose::ServiceSensitiveData => &texts.service_sensitive_data,
                ConsentPurpose::Newsletter => &texts.newsletter,
                ConsentPurpose::WhatsappMessaging => {
                    "Autorizo o escritório a enviar notificações e mensagens pelo WhatsApp. Posso revogar essa autorização a qualquer momento, sem custo."
                }
            };
            create!(ContactConsent {
                firm_id: firm_id,
                contact_id: contact.id,
                purpose: purpose.key(),
                status: "active",
                authorized_address: authorized_address.clone(),
                text_version: texts.version.clone(),
                text_hash: hex::encode(Sha256::digest(text.as_bytes())),
                recorded_at: now.clone(),
                channel: channel.name.clone(),
                ip_address: channel.ip_address.clone(),
                user_agent: channel.user_agent.clone(),
                recorded_by_id: channel.actor_id,
            })
            .await?;
        }

        if duplicate.is_none() {
            ContactCreated {
                firm_id,
                actor_user_id: channel.actor_id,
                contact_id: contact.id,
                source: contact.source.clone(),
            }
            .dispatch()
            .await?;
        }
        Ok(contact)
    })
    .await
}

#[derive(db::FromRow)]
struct Candidate {
    id: i64,
    email: Option<String>,
    phone: Option<String>,
}

async fn find_duplicate(
    tx: &mut db::AnyTransaction<'_>,
    firm_id: i64,
    intake: &LeadIntake,
) -> laravel::Result<Option<(i64, &'static str)>> {
    let email = intake.email.as_deref().and_then(normalize_email);
    let phone = intake.phone.as_deref().and_then(normalize_phone);
    if email.is_none() && phone.is_none() {
        return Ok(None);
    }
    let candidates = tx.query(
        "SELECT c.id, c.email, c.phone FROM contacts c
         WHERE c.firm_id = $1 AND c.anonymized_at IS NULL AND c.contact_type <> 'client'
           AND EXISTS (SELECT 1 FROM opportunities o WHERE o.firm_id = c.firm_id AND o.contact_id = c.id AND o.status = 'open')
           AND NOT EXISTS (SELECT 1 FROM opportunities o WHERE o.firm_id = c.firm_id AND o.contact_id = c.id AND o.status = 'won')
         ORDER BY COALESCE((SELECT max(i.occurred_at) FROM contact_interactions i
             WHERE i.firm_id = c.firm_id AND i.contact_id = c.id), c.created_at) DESC, c.id",
    ).bind(firm_id).select_as::<Candidate>().await?;
    let mut phone_match = None;
    let mut best = None;
    for candidate in candidates {
        if email.is_some() && candidate.email.as_deref().and_then(normalize_email) == email {
            best = Some((candidate.id, "email"));
            break;
        }
        if phone_match.is_none() && phone.is_some() && candidate.phone.as_deref().and_then(normalize_phone) == phone {
            phone_match = Some((candidate.id, "phone"));
        }
    }
    let duplicate = best.or(phone_match);
    if let Some((id, _)) = duplicate {
        tx.query("SELECT id FROM contacts WHERE firm_id = $1 AND id = $2 FOR UPDATE")
            .bind(firm_id)
            .bind(id)
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
    }
    Ok(duplicate)
}

async fn newsletter_consent_states(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<ContactConsent>> {
    let mut addresses = std::collections::HashSet::new();
    Ok(ContactConsent::query()
        .filter(
            ContactConsent::firm_id.eq(firm_id)
                & ContactConsent::contact_id.eq(contact_id)
                & ContactConsent::purpose.eq(ConsentPurpose::Newsletter.key()),
        )
        .order_by(ContactConsent::id.desc())
        .get()
        .await?
        .into_iter()
        .filter(|row| addresses.insert(row.authorized_address.clone()))
        .collect())
}

pub async fn current_consent(
    firm_id: i64,
    contact_id: i64,
    purpose: ConsentPurpose,
) -> laravel::Result<Option<ContactConsent>> {
    if purpose == ConsentPurpose::Newsletter {
        let states = newsletter_consent_states(firm_id, contact_id).await?;
        let active = states.iter().position(|consent| consent.status == "active");
        return Ok(states.into_iter().nth(active.unwrap_or_default()));
    }
    ContactConsent::query()
        .filter(
            ContactConsent::firm_id.eq(firm_id)
                & ContactConsent::contact_id.eq(contact_id)
                & ContactConsent::purpose.eq(purpose.key()),
        )
        .order_by(ContactConsent::id.desc())
        .first()
        .await
}

pub async fn revoke(user: &User, contact: Contact, purpose: ConsentPurpose) -> laravel::Result<()> {
    db::transaction(async |tx| {
        tx.query("SELECT id FROM contacts WHERE firm_id = $1 AND id = $2 FOR UPDATE")
            .bind(contact.firm_id)
            .bind(contact.id)
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let id = contact.id;
        let states = if purpose == ConsentPurpose::Newsletter {
            newsletter_consent_states(contact.firm_id, id).await?
        } else {
            current_consent(contact.firm_id, id, purpose).await?.into_iter().collect()
        };
        let Some(previous) = states.first() else {
            return Err(laravel::abort(404));
        };
        user.authorize(ContactConsentPolicy::revoke, previous).await?;
        let grants = states.into_iter().filter(|row| row.status == "active").collect::<Vec<_>>();
        if grants.is_empty() {
            return Ok(());
        }

        let disposition = if purpose == ConsentPurpose::ServiceSensitiveData {
            // Retention follows the facts (a won matter or a linked case), not the contact type.
            Some(if crm_funnel::has_proceedings_ground(contact.firm_id, id).await? {
                "retained_art_11_ii_d"
            } else {
                "cleared"
            })
        } else {
            None
        };

        let now = laravel::now();
        for previous in grants {
            let revocation = create!(ContactConsent {
                firm_id: contact.firm_id,
                contact_id: id,
                purpose: purpose.key(),
                status: "revoked",
                authorized_address: previous.authorized_address,
                text_version: previous.text_version,
                text_hash: previous.text_hash,
                recorded_at: now.clone(),
                channel: "staff",
                recorded_by_id: Some(user.id),
                revoked_at: Some(now.clone()),
                grant_id: Some(previous.id),
                disposition: disposition.map(str::to_owned),
            })
            .await?;

            if purpose == ConsentPurpose::WhatsappMessaging {
                tx.query(
                    "UPDATE whatsapp_threads
                     SET opted_out_at = COALESCE(opted_out_at, $1), updated_at = $1
                     WHERE firm_id = $2 AND contact_id = $3",
                )
                .bind(now.timestamp())
                .bind(contact.firm_id)
                .bind(id)
                .update()
                .await?;
            }
            if disposition == Some("cleared") {
                tx.query(
                    "UPDATE contacts SET subject = NULL, description = NULL, updated_at = $1 WHERE firm_id = $2 AND id = $3",
                )
                .bind(now.timestamp())
                .bind(contact.firm_id)
                .bind(id)
                .update()
                .await?;
                tx.query("SELECT set_config('actaz.contact_interaction_revocation', $1, true)")
                    .bind(revocation.id.to_string())
                    .statement()
                    .await?;
                tx.query(
                    "UPDATE contact_interactions SET summary = NULL, summary_cleared_by_id = $1
                     WHERE firm_id = $2 AND contact_id = $3 AND summary IS NOT NULL",
                )
                .bind(revocation.id)
                .bind(contact.firm_id)
                .bind(id)
                .update()
                .await?;
                tx.query("SELECT set_config('actaz.contact_interaction_revocation', '', true)")
                    .statement()
                    .await?;
            }
        }
        record_activity(
            Some(contact.firm_id),
            Some(user.id),
            "contact.consent_revoked",
            Some("contact"),
            Some(id),
            json!({ "purpose": purpose.key(), "disposition": disposition }),
        )
        .await?;
        Ok(())
    })
    .await
}
