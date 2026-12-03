use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::model::create;
use laravel::prelude::*;

pub mod publication_ops;

use crate::events::ContactCreated;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{Contact, ContactPolicy, User};

#[laravel::input]
#[validate(authenticated)]
pub struct StoreContactInput {
    #[validate(required, max_length(255))]
    pub name: String,
    #[validate(email, max_length(255))]
    pub email: Option<String>,
    #[validate(max_length(50))]
    pub phone: Option<String>,
    #[validate(max_length(255))]
    pub subject: Option<String>,
}

#[laravel::auth::page(home)]
pub async fn dashboard(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    // Stagnation alerts widget (#31)
    let stagnation_alerts =
        crate::http::handlers::law::stagnation_alerts::dashboard_summary(&user, ctx.firm.id).await?;
    let publication_ops = publication_ops::widget(&user, ctx.firm.id).await?;

    Ok(inertia::render(
        "Erp/Dashboard",
        props! {
            firm => ctx.firm,
            stagnation_alerts => stagnation_alerts,
            publication_ops => publication_ops,
        },
    )
    .without_ssr())
}

pub async fn module_placeholder(
    Authenticated(user): Authenticated<User>,
    area: &str,
    slug: &str,
    title: &str,
    description: &str,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;

    Ok(inertia::render(
        "Erp/ModulePlaceholder",
        props! {
            firm => ctx.firm,
            area => area,
            slug => slug,
            title => title,
            description => description,
        },
    )
    .without_ssr())
}

pub async fn show_contact(
    Authenticated(user): Authenticated<User>,
    Params(contact_id): Params<i64>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;

    let Some(contact) = Contact::query()
        .filter(Contact::id.eq(contact_id) & Contact::firm_id.eq(ctx.firm.id))
        .first()
        .await?
    else {
        return Err(laravel::abort(404));
    };

    user.authorize(ContactPolicy::view, &contact).await?;

    Ok(inertia::render(
        "Erp/ModulePlaceholder",
        props! {
            firm => ctx.firm,
            area => "crm",
            slug => "contacts",
            title => contact.name,
            description => "Detalhes do contato no CRM.",
        },
    )
    .without_ssr())
}

pub async fn store_contact(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<StoreContactInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(ContactPolicy::create, ctx.firm.id).await?;

    let contact = create!(Contact {
        firm_id: ctx.firm.id,
        contact_type: "lead",
        status: "new",
        source: "manual",
        name: input.name,
        email: input.email,
        phone: input.phone,
        subject: input.subject,
    })
    .await?;

    ContactCreated {
        firm_id: ctx.firm.id,
        actor_user_id: Some(user.id),
        contact_id: contact.id,
        source: contact.source,
    }
    .dispatch()
    .await?;

    Ok(Redirect::to("/erp/crm/clientes"))
}
