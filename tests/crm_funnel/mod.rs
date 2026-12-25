use app::models::{Contact, Firm, FirmUser, Permission, ProfilePermission, User};
use laravel::testing::prelude::*;
use laravel::{db, model::create};

use crate::common::crm::stage;

mod board;
mod case;
mod closed_person;
mod distribution;
mod intake;
mod reopen;

const BOARD: &str = "/erp/crm/funil";

async fn seeded() -> laravel::Result<(Firm, User, User)> {
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    let collaborator = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    Ok((firm, admin, collaborator))
}

async fn intake(app: &Application, firm_id: i64, user: &User, name: &str) -> laravel::Result<(i64, i64)> {
    app.post("/erp/crm/contacts")
        .acting_as(user)
        .form([("name", name)])
        .await
        .assert_redirect_to("/erp/crm/contacts");
    let contact = Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::name.eq(name))
        .first_or_fail()
        .await?;
    let contact_id = contact.id;
    let opportunity =
        db::query!("SELECT id FROM opportunities WHERE firm_id = {firm_id} AND contact_id = {contact_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    Ok((contact_id, opportunity))
}

/// Grants the Collaborator's profile `crm.funnel.manage` and returns their membership.
async fn grant_funnel_manage(collaborator: &User, firm_id: i64) -> laravel::Result<FirmUser> {
    let membership = FirmUser::active_in_firm(collaborator.id, firm_id).await?.unwrap();
    let permission = Permission::query()
        .filter(Permission::key.eq("crm.funnel.manage"))
        .first_or_fail()
        .await?;
    create!(ProfilePermission {
        profile_id: membership.profile_id,
        permission_id: permission.id
    })
    .await?;
    Ok(membership)
}
