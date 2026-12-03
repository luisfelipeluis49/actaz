//! Lawyers' OAB registrations, managed from ADM > Usuários (#27). Nothing is backfilled; admins enter the data.

use laravel::auth::Authenticated;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde_json::json;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::member_oab_registration::OAB_KIND_PRINCIPAL;
use crate::models::{FirmUser, MemberOabRegistration, MemberOabRegistrationPolicy, User, record_activity};
use crate::support::oab::normalize_number;

const SUBJECT_TYPE: &str = "MemberOabRegistration";
const USERS_PATH: &str = "/adm/users";

#[laravel::input]
#[validate(authenticated)]
pub struct StoreOabRegistrationInput {
    #[validate(
        required.message("Informe o número da inscrição."),
        max_length(16).message("Use no máximo :max caracteres.")
    )]
    pub number: String,
    #[validate(
        required.message("Selecione a seccional."),
        one_of(
            "AC", "AL", "AP", "AM", "BA", "CE", "DF", "ES", "GO", "MA", "MT", "MS", "MG", "PA", "PB", "PR", "PE", "PI",
            "RJ", "RN", "RS", "RO", "RR", "SC", "SP", "SE", "TO"
        )
        .message("Selecione uma das 27 seccionais da OAB.")
    )]
    pub state: String,
    #[validate(
        required.message("Selecione o tipo de inscrição."),
        one_of("principal", "supplementary").message("Selecione um tipo de inscrição válido.")
    )]
    pub kind: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateOabRegistrationInput {
    pub active: bool,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(member_id): Params<i64>,
    Valid(input): Valid<StoreOabRegistrationInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(MemberOabRegistrationPolicy::manage_any, ctx.firm.id)
        .await?;

    let membership = FirmUser::query()
        .filter(FirmUser::id.eq(member_id) & FirmUser::firm_id.eq(ctx.firm.id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    let Some(number) = normalize_number(&input.number) else {
        return Err(invalid(
            "number",
            "Informe apenas os números da inscrição (e a letra final, se houver).",
        ));
    };

    let duplicate = MemberOabRegistration::query()
        .filter(
            MemberOabRegistration::firm_id.eq(ctx.firm.id)
                & MemberOabRegistration::number.eq(number.clone())
                & MemberOabRegistration::state.eq(input.state.clone()),
        )
        .exists()
        .await?;
    if duplicate {
        return Err(invalid("number", "Esta inscrição já está cadastrada no escritório."));
    }

    if input.kind == OAB_KIND_PRINCIPAL {
        let has_principal = MemberOabRegistration::query()
            .filter(
                MemberOabRegistration::firm_id.eq(ctx.firm.id)
                    & MemberOabRegistration::user_id.eq(membership.user_id)
                    & MemberOabRegistration::kind.eq(OAB_KIND_PRINCIPAL)
                    & MemberOabRegistration::active.eq(true),
            )
            .exists()
            .await?;
        if has_principal {
            return Err(invalid(
                "kind",
                "Este membro já tem uma inscrição principal ativa; cadastre a nova como suplementar.",
            ));
        }
    }

    let registration = create!(MemberOabRegistration {
        firm_id: ctx.firm.id,
        user_id: membership.user_id,
        number,
        state: input.state,
        kind: input.kind,
        active: true,
    })
    .await?;

    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "oab_registration.created",
        Some(SUBJECT_TYPE),
        Some(registration.id),
        json!({ "user_id": registration.user_id, "state": registration.state, "kind": registration.kind }),
    )
    .await?;

    Ok(Redirect::to(USERS_PATH).with("status", "Inscrição na OAB cadastrada."))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<UpdateOabRegistrationInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let mut registration = find_in_firm(ctx.firm.id, id).await?;
    user.authorize(MemberOabRegistrationPolicy::manage, &registration)
        .await?;

    if registration.active != input.active {
        update!(registration { active: input.active }).await?;
        record_activity(
            Some(ctx.firm.id),
            Some(user.id),
            if input.active {
                "oab_registration.activated"
            } else {
                "oab_registration.deactivated"
            },
            Some(SUBJECT_TYPE),
            Some(registration.id),
            json!({ "user_id": registration.user_id }),
        )
        .await?;
    }

    Ok(Redirect::to(USERS_PATH).with("status", "Inscrição na OAB atualizada."))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let registration = find_in_firm(ctx.firm.id, id).await?;
    user.authorize(MemberOabRegistrationPolicy::manage, &registration)
        .await?;

    let (registration_id, user_id) = (registration.id, registration.user_id);
    registration.delete().await?;

    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "oab_registration.deleted",
        Some(SUBJECT_TYPE),
        Some(registration_id),
        json!({ "user_id": user_id }),
    )
    .await?;

    Ok(Redirect::to(USERS_PATH).with("status", "Inscrição na OAB removida."))
}

async fn find_in_firm(firm_id: i64, id: i64) -> laravel::Result<MemberOabRegistration> {
    MemberOabRegistration::query()
        .filter(MemberOabRegistration::id.eq(id) & MemberOabRegistration::firm_id.eq(firm_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

fn invalid(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field, message);
    errors.into()
}
