//! Lawyers' OAB registrations under ADM > Usuários (#27, spike 0007 draft 2).

use app::models::{Firm, FirmUser, MemberOabRegistration, Profile, User};
use laravel::model::create;
use laravel::testing::prelude::*;

struct World {
    firm_a: Firm,
    admin_a: User,
    lawyer_a: User,
    lawyer_membership: FirmUser,
    admin_b: User,
    registration_b: MemberOabRegistration,
}

async fn foreign_firm_with_registration() -> laravel::Result<(User, MemberOabRegistration)> {
    let firm_b = create!(Firm::factory() {
        name: "Outro Escritório",
        slug: "outro-escritorio",
    })
    .await?;
    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first()
        .await?
        .expect("admin profile");
    let admin_b = create!(User::factory() {
        name: "Admin B",
        email: "admin-b@outro.com.br",
    })
    .await?;
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: admin_b.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;
    let registration_b = create!(MemberOabRegistration::factory() {
        firm_id: firm_b.id,
        user_id: admin_b.id,
        number: "999300",
        state: "RJ",
    })
    .await?;
    Ok((admin_b, registration_b))
}

async fn world() -> laravel::Result<World> {
    let firm_a = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm");
    let admin_a = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("seeded admin");
    let lawyer_a = User::query()
        .filter(User::email.eq("autonomo@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("seeded lawyer");
    let lawyer_membership = FirmUser::query()
        .filter(FirmUser::firm_id.eq(firm_a.id) & FirmUser::user_id.eq(lawyer_a.id))
        .first()
        .await?
        .expect("membership");

    let (admin_b, registration_b) = foreign_firm_with_registration().await?;

    Ok(World {
        firm_a,
        admin_a,
        lawyer_a,
        lawyer_membership,
        admin_b,
        registration_b,
    })
}

fn store_path(member: &FirmUser) -> String {
    format!("/adm/users/{}/oab", member.id)
}

async fn register_principal_and_supplementary(app: &Application, w: &World) {
    app.post(store_path(&w.lawyer_membership))
        .acting_as(&w.admin_a)
        .form([("number", "0999100"), ("state", "SP"), ("kind", "principal")])
        .await
        .assert_redirect();
    app.post(store_path(&w.lawyer_membership))
        .acting_as(&w.admin_a)
        .form([("number", "999100"), ("state", "RJ"), ("kind", "supplementary")])
        .await
        .assert_redirect();
}

async fn assert_registrations_listed(app: &Application, w: &World) {
    app.assert_database_has(
        "member_oab_registrations",
        json!({ "firm_id": w.firm_a.id, "user_id": w.lawyer_a.id, "number": "999100", "state": "SP", "kind": "principal", "active": true }),
    )
    .await;
    app.assert_database_has(
        "member_oab_registrations",
        json!({ "firm_id": w.firm_a.id, "user_id": w.lawyer_a.id, "number": "999100", "state": "RJ", "kind": "supplementary" }),
    )
    .await;
    app.assert_database_has("activity_log", json!({ "action": "oab_registration.created" }))
        .await;

    app.get("/adm/users")
        .acting_as(&w.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Adm/Users")
        .has_count("oab_sections", 27)
        .satisfies("members", |members: Vec<serde_json::Value>| {
            members
                .iter()
                .any(|m| m["oab_registrations"].as_array().is_some_and(|r| r.len() == 2))
        });
}

#[laravel::test]
async fn admins_register_principal_and_supplementary_registrations(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    register_principal_and_supplementary(&app, &w).await;
    assert_registrations_listed(&app, &w).await;
    Ok(())
}

#[laravel::test]
async fn the_state_must_be_one_of_the_27_sections(app: Application) -> laravel::Result<()> {
    let w = world().await?;

    app.post(store_path(&w.lawyer_membership))
        .acting_as(&w.admin_a)
        .form([("number", "999100"), ("state", "XX"), ("kind", "principal")])
        .await
        .assert_invalid_messages(&[("state", "Selecione uma das 27 seccionais da OAB.")]);
    app.post(store_path(&w.lawyer_membership))
        .acting_as(&w.admin_a)
        .form([("number", "999100"), ("state", "SP"), ("kind", "outro")])
        .await
        .assert_invalid_messages(&[("kind", "Selecione um tipo de inscrição válido.")]);
    app.post(store_path(&w.lawyer_membership))
        .acting_as(&w.admin_a)
        .form([("number", "12-AB"), ("state", "SP"), ("kind", "principal")])
        .await
        .assert_invalid_messages(&[("number", "Informe apenas os números")]);
    app.post(store_path(&w.lawyer_membership))
        .acting_as(&w.admin_a)
        .form([("number", ""), ("state", ""), ("kind", "principal")])
        .await
        .assert_invalid_messages(&[
            ("number", "Informe o número da inscrição."),
            ("state", "Selecione a seccional."),
        ]);

    assert_eq!(
        MemberOabRegistration::query()
            .filter(MemberOabRegistration::firm_id.eq(w.firm_a.id))
            .count()
            .await?,
        0
    );

    Ok(())
}

#[laravel::test]
async fn a_registration_is_unique_within_the_firm(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let admin_membership = FirmUser::query()
        .filter(FirmUser::firm_id.eq(w.firm_a.id) & FirmUser::user_id.eq(w.admin_a.id))
        .first()
        .await?
        .expect("membership");
    create!(MemberOabRegistration::factory() {
        firm_id: w.firm_a.id,
        user_id: w.lawyer_a.id,
        number: "999100",
        state: "SP",
    })
    .await?;

    app.post(store_path(&admin_membership))
        .acting_as(&w.admin_a)
        .form([("number", "999100"), ("state", "SP"), ("kind", "principal")])
        .await
        .assert_invalid_messages(&[("number", "Esta inscrição já está cadastrada no escritório.")]);

    // Another firm may hold the same pair: uniqueness is per firm, on (firm_id, number, state).
    app.post(store_path(&admin_membership))
        .acting_as(&w.admin_a)
        .form([("number", "999300"), ("state", "RJ"), ("kind", "principal")])
        .await
        .assert_redirect();

    // One active principal registration per member.
    app.post(store_path(&w.lawyer_membership))
        .acting_as(&w.admin_a)
        .form([("number", "999101"), ("state", "MG"), ("kind", "principal")])
        .await
        .assert_invalid_messages(&[("kind", "já tem uma inscrição principal ativa")]);

    Ok(())
}

#[laravel::test]
async fn registrations_can_be_deactivated_and_removed(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let registration = create!(MemberOabRegistration::factory().supplementary() {
        firm_id: w.firm_a.id,
        user_id: w.lawyer_a.id,
        number: "999100",
        state: "PR",
    })
    .await?;

    app.patch(format!("/adm/oab/{}", registration.id))
        .acting_as(&w.admin_a)
        .form([("active", "false")])
        .await
        .assert_redirect();
    assert!(!MemberOabRegistration::find_or_fail(registration.id).await?.active);
    app.assert_database_has("activity_log", json!({ "action": "oab_registration.deactivated" }))
        .await;

    app.delete(format!("/adm/oab/{}", registration.id))
        .acting_as(&w.admin_a)
        .await
        .assert_redirect();
    app.assert_model_missing(&registration).await;

    Ok(())
}

async fn assert_foreign_mutations_rejected(app: &Application, w: &World) -> laravel::Result<()> {
    app.patch(format!("/adm/oab/{}", w.registration_b.id))
        .acting_as(&w.admin_a)
        .form([("active", "false")])
        .await
        .assert_status(404);
    app.delete(format!("/adm/oab/{}", w.registration_b.id))
        .acting_as(&w.admin_a)
        .await
        .assert_status(404);
    app.post(store_path(&w.lawyer_membership))
        .acting_as(&w.admin_b)
        .form([("number", "999100"), ("state", "SP"), ("kind", "principal")])
        .await
        .assert_status(404);
    assert!(MemberOabRegistration::find_or_fail(w.registration_b.id).await?.active);
    Ok(())
}

async fn non_admin_forbidden_and_listing_scoped(app: &Application, w: &World) {
    // adm.users.manage is required (the autonomous lawyer profile does not have it).
    app.post(store_path(&w.lawyer_membership))
        .acting_as(&w.lawyer_a)
        .form([("number", "999100"), ("state", "SP"), ("kind", "principal")])
        .await
        .assert_forbidden();

    app.get("/adm/users")
        .acting_as(&w.admin_b)
        .await
        .assert_ok()
        .assert_inertia()
        .satisfies("members", |members: Vec<serde_json::Value>| {
            members.iter().all(|m| {
                m["oab_registrations"]
                    .as_array()
                    .is_some_and(|r| r.iter().all(|reg| reg["number"] == "999300"))
            })
        });
}

#[laravel::test]
async fn other_firms_and_non_admins_are_rejected(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    assert_foreign_mutations_rejected(&app, &w).await?;
    non_admin_forbidden_and_listing_scoped(&app, &w).await;
    Ok(())
}
