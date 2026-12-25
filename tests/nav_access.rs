//! What the menus offer is what the server allows (#519). `resources/js/layouts/erp/nav-access.json` lists every
//! entry of the sidebar, of "Novo" and of the command menu (kept complete by `tests/nav-access.test.mjs`), and each
//! seeded profile opens all of them here.

use app::models::User;
use laravel::testing::prelude::*;
use serde::Deserialize;
use serde_json::Value;

use crate::common::inertia::asset_version;
use crate::common::members::seeded_user;

/// The demo account of each seeded profile.
const PROFILES: [(&str, &str); 4] = [
    ("Administrator", "admin@gammarogoncalves.com.br"),
    ("AutonomousLawyer", "autonomo@gammarogoncalves.com.br"),
    ("SupervisedLawyer", "supervisionado@gammarogoncalves.com.br"),
    ("Collaborator", "colaborador@gammarogoncalves.com.br"),
];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    menu: String,
    href: String,
    permissions: Vec<String>,
    administrator_only: bool,
    follow_ups: bool,
    #[serde(default)]
    site_identity: bool,
}

/// The follow-ups page opens for anyone who sees contacts, and is empty for a member who never receives one: the menu
/// leaves it out for them on purpose.
fn hidden_on_purpose(entry: &Entry, props: &Value) -> bool {
    entry.follow_ups && props["auth"]["can_receive_follow_ups"] != true
}

/// The rule of `canSeeNavItem`, applied to the props the page gets.
fn offered(entry: &Entry, props: &Value) -> bool {
    let auth = &props["auth"];
    let held = auth["permissions"].as_array().expect("permissions");
    let has = entry
        .permissions
        .iter()
        .any(|wanted| held.iter().any(|key| key == wanted));
    (entry.permissions.is_empty() || has)
        && (!entry.administrator_only || auth["is_administrator"] == true)
        && (!entry.follow_ups || auth["can_receive_follow_ups"] == true)
        && (!entry.site_identity || !props["siteIdentity"].is_null())
}

async fn mismatches(app: &Application, profile: &str, user: &User, entries: &[Entry]) -> Vec<String> {
    let version = asset_version(app).await;
    let home = app
        .get("/erp")
        .header("x-inertia", "true")
        .header("x-inertia-version", &version)
        .acting_as(user)
        .await;
    let props = home.assert_ok().json()["props"].clone();
    let mut wrong = Vec::new();
    for entry in entries {
        let status = app.get(entry.href.as_str()).acting_as(user).await.status().as_u16();
        let offered = offered(entry, &props);
        let agrees = if offered {
            status == 200
        } else {
            matches!(status, 403 | 404) || (status == 200 && hidden_on_purpose(entry, &props))
        };
        if !agrees {
            let Entry { menu, href, .. } = entry;
            wrong.push(format!("{profile}: {menu} {href} offered={offered} answered {status}"));
        }
    }
    wrong
}

#[laravel::test]
async fn the_menus_offer_what_each_profile_may_open(app: Application) -> laravel::Result<()> {
    let entries: Vec<Entry> =
        serde_json::from_str(include_str!("../resources/js/layouts/erp/nav-access.json")).expect("nav-access.json");
    let mut wrong = Vec::new();
    for (profile, email) in PROFILES {
        let user = seeded_user(email).await?;
        wrong.extend(mismatches(&app, profile, &user, &entries).await);
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    Ok(())
}
