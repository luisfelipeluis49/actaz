use laravel::auth::policy;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::models::{FirmUser, User};

/// A firm member's OAB registration (`docs/domain/publications.md`). The publication matcher keys on
/// `(number, state)`, because OAB numbers are only unique within a section.
#[model]
pub struct MemberOabRegistration {
    pub id: i64,
    pub firm_id: i64,
    pub user_id: i64,
    /// Normalised with [`crate::support::oab::normalize_number`].
    pub number: String,
    /// One of the 27 sections ([`crate::support::oab::OAB_SECTIONS`]).
    pub state: String,
    /// One of [`OAB_KINDS`].
    pub kind: String,
    #[default]
    pub active: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Inscrição principal and inscrição suplementar (Lei 8.906/1994, Art. 10 caput and §2º).
pub const OAB_KIND_PRINCIPAL: &str = "principal";
pub const OAB_KIND_SUPPLEMENTARY: &str = "supplementary";
pub const OAB_KINDS: &[&str] = &[OAB_KIND_PRINCIPAL, OAB_KIND_SUPPLEMENTARY];

impl MemberOabRegistration {
    /// Display form, e.g. `OAB/SP 123456`.
    pub fn label(&self) -> String {
        format!("OAB/{} {}", self.state, self.number)
    }

    /// Active registrations of active members of the firm: the pairs the matcher and the DJEN queries use.
    pub async fn active_pairs(firm_id: i64) -> laravel::Result<Vec<MemberOabRegistration>> {
        let registrations = MemberOabRegistration::query()
            .filter(MemberOabRegistration::firm_id.eq(firm_id) & MemberOabRegistration::active.eq(true))
            .order_by(MemberOabRegistration::id.asc())
            .get()
            .await?;

        let mut active = Vec::with_capacity(registrations.len());
        for registration in registrations {
            if FirmUser::active_in_firm(registration.user_id, firm_id).await?.is_some() {
                active.push(registration);
            }
        }

        Ok(active)
    }
}

pub struct MemberOabRegistrationPolicy;

/// OAB registrations are managed with the users screen, under `adm.users.manage`.
#[policy]
impl MemberOabRegistrationPolicy {
    pub async fn manage_any(user: &User, firm_id: i64) -> bool {
        Self::has(user, firm_id).await
    }

    pub async fn manage(user: &User, registration: &MemberOabRegistration) -> bool {
        Self::has(user, registration.firm_id).await
    }
}

impl MemberOabRegistrationPolicy {
    async fn has(user: &User, firm_id: i64) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, "adm.users.manage")
            .await
            .unwrap_or(false)
    }
}

#[factory(MemberOabRegistration)]
pub struct MemberOabRegistrationFactory;

impl MemberOabRegistrationFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<MemberOabRegistration> {
        create!(MemberOabRegistration {
            firm_id: 1,
            user_id: 1,
            number: format!("9{:05}", fake.unique().number::<u32>(1..=99_999)),
            state: "SP",
            kind: OAB_KIND_PRINCIPAL,
        })
    }

    pub fn supplementary(self) -> Self {
        self.state(|registration, _| registration.kind(OAB_KIND_SUPPLEMENTARY))
    }
}
