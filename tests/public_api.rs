use app::models::{ActivityLog, Contact, Deadline, Firm, FirmUser, Hearing, LegalCase, PersonalAccessToken, Profile};
use app::services::public_api::{self, PublicApiRateLimitOverride};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use laravel::time::civil::date;

use crate::common::members::{ADMIN_EMAIL, member_with_permissions, seeded_firm, seeded_profile, seeded_user};

#[laravel::test]
async fn pat_blocks_scope_escalation_and_respects_live_rbac_revocation(app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let collab = seeded_user("colaborador@gammarogoncalves.com.br").await?;
    app.post("/adm/api/tokens")
        .acting_as(&collab)
        .json(json!({ "name": "Esc", "scopes": ["webhooks:manage"] }))
        .await
        .assert_forbidden();

    let viewer = member_with_permissions(&firm, &["law.cases.view"]).await?;
    let issued = public_api::create_token(firm.id, viewer.id, "BI", &["cases:read".to_string()], None).await?;
    let case = create!(LegalCase::factory() { firm_id: firm.id, title: "Caso API" }).await?;
    let bearer = format!("Bearer {}", issued.plaintext);
    app.get(format!("/api/v1/cases/{}", case.id))
        .header("Authorization", &bearer)
        .await
        .assert_ok();

    let empty = Profile::factory().create().await?;
    db::query!("UPDATE firm_user SET profile_id = {empty.id} WHERE firm_id = {firm.id} AND user_id = {viewer.id}")
        .update()
        .await?;
    app.get(format!("/api/v1/cases/{}", case.id))
        .header("Authorization", &bearer)
        .await
        .assert_forbidden();
    let me = app.get("/api/v1/me").header("Authorization", &bearer).await;
    me.assert_ok();
    assert_eq!(me.json()["scopes"], json!([]));
    Ok(())
}

#[laravel::test]
async fn pat_lifecycle_expiry_rotation_revocation_and_audit(app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    let issued = public_api::create_token(firm.id, admin.id, "CLI", &["cases:read".to_string()], Some(90)).await?;
    let old_bearer = format!("Bearer {}", issued.plaintext);

    app.get("/api/v1/me")
        .header("Authorization", &old_bearer)
        .await
        .assert_ok();
    let rotated = public_api::rotate_token(firm.id, admin.id, issued.token.id).await?;
    let new_bearer = format!("Bearer {}", rotated.plaintext);
    app.get("/api/v1/me")
        .header("Authorization", &old_bearer)
        .await
        .assert_unauthorized();
    app.get("/api/v1/me")
        .header("Authorization", &new_bearer)
        .await
        .assert_ok();

    public_api::revoke_token(firm.id, admin.id, issued.token.id).await?;
    app.get("/api/v1/me")
        .header("Authorization", &new_bearer)
        .await
        .assert_unauthorized();

    let exp = public_api::create_token(firm.id, admin.id, "Exp", &["cases:read".to_string()], None).await?;
    app.travel(91.days());
    app.get("/api/v1/me")
        .header("Authorization", format!("Bearer {}", exp.plaintext))
        .await
        .assert_unauthorized();
    assert_token_audit_actions(firm.id).await
}

async fn assert_token_audit_actions(firm_id: i64) -> laravel::Result<()> {
    for action in [
        "api_token.created",
        "api_token.used",
        "api_token.rotated",
        "api_token.revoked",
    ] {
        let exists = ActivityLog::query()
            .filter(ActivityLog::firm_id.eq(firm_id) & ActivityLog::action.eq(action))
            .exists()
            .await?;
        assert!(exists, "expected audit entry for {action}");
    }
    Ok(())
}

#[laravel::test]
async fn pat_excludes_sealed_cases_and_enforces_cross_firm_isolation(app: Application) -> laravel::Result<()> {
    let firm_a = seeded_firm().await?;
    let admin_a = seeded_user(ADMIN_EMAIL).await?;
    let firm_b = create!(Firm::factory() {}).await?;
    let open = create!(LegalCase::factory() { firm_id: firm_a.id, title: "Ação Aberta" }).await?;
    let mut sealed = create!(LegalCase::factory() { firm_id: firm_a.id, title: "Segredo Total" }).await?;
    sealed.seal(admin_a.id).await?;
    let other = create!(LegalCase::factory() { firm_id: firm_b.id, title: "Outro Escritório" }).await?;
    seed_case_children(firm_a.id, open.id, sealed.id).await?;

    let scopes = vec!["cases:read".into(), "deadlines:read".into(), "hearings:read".into()];
    let issued = public_api::create_token(firm_a.id, admin_a.id, "Read", &scopes, None).await?;
    let bearer = format!("Bearer {}", issued.plaintext);
    assert_sealed_and_cross_firm_filtered(&app, &bearer, open.id, sealed.id, other.id).await;
    Ok(())
}

async fn seed_case_children(firm_id: i64, open_id: i64, sealed_id: i64) -> laravel::Result<()> {
    create!(Deadline::factory() { firm_id, legal_case_id: open_id, title: "Prazo Aberto" }).await?;
    create!(Deadline::factory() { firm_id, legal_case_id: sealed_id, title: "Prazo Sigiloso" }).await?;
    create!(Hearing::factory() { firm_id, legal_case_id: open_id }).await?;
    create!(Hearing::factory() { firm_id, legal_case_id: sealed_id }).await?;
    Ok(())
}

async fn assert_sealed_and_cross_firm_filtered(
    app: &Application,
    bearer: &str,
    open_id: i64,
    sealed_id: i64,
    other_id: i64,
) {
    app.get(format!("/api/v1/cases/{sealed_id}"))
        .header("Authorization", bearer)
        .await
        .assert_not_found();
    app.get(format!("/api/v1/cases/{other_id}"))
        .header("Authorization", bearer)
        .await
        .assert_not_found();
    assert_list_contains_only_open(app, bearer, "/api/v1/cases", "id", open_id, &[sealed_id, other_id]).await;
    assert_list_contains_only_open(app, bearer, "/api/v1/deadlines", "legal_case_id", open_id, &[sealed_id]).await;
    assert_list_contains_only_open(app, bearer, "/api/v1/hearings", "legal_case_id", open_id, &[sealed_id]).await;
}

async fn assert_list_contains_only_open(
    app: &Application,
    bearer: &str,
    path: &str,
    key: &str,
    included: i64,
    excluded: &[i64],
) {
    let body = app.get(path).header("Authorization", bearer).await.json();
    let ids: Vec<i64> = body["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v[key].as_i64().unwrap())
        .collect();
    assert!(ids.contains(&included), "{path} missing {included}");
    for id in excluded {
        assert!(!ids.contains(id), "{path} leaked {id}");
    }
}

#[laravel::test]
async fn pat_contacts_excludes_anonymized_records(app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    let active = create!(Contact::factory() { firm_id: firm.id, name: "Cliente Ativo" }).await?;
    let anon = create!(Contact::factory() {
        firm_id: firm.id,
        name: "Anonimizado",
        anonymized_at: Some(laravel::now().timestamp()),
    })
    .await?;
    let issued = public_api::create_token(firm.id, admin.id, "CRM", &["contacts:read".to_string()], None).await?;
    let bearer = format!("Bearer {}", issued.plaintext);
    assert_list_contains_only_open(&app, &bearer, "/api/v1/contacts", "id", active.id, &[anon.id]).await;
    Ok(())
}

#[laravel::test]
async fn pat_cannot_access_privileged_routes_and_enforces_rate_limits(app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    let issued = public_api::create_token(firm.id, admin.id, "Admin PAT", &["cases:read".to_string()], None).await?;
    let bearer = format!("Bearer {}", issued.plaintext);

    app.post("/adm/api/tokens")
        .acting_as(&admin)
        .header("Authorization", &bearer)
        .json(json!({ "name": "Nested", "scopes": ["cases:read"] }))
        .await
        .assert_forbidden();
    app.post("/seguranca/senha")
        .acting_as(&admin)
        .header("Authorization", &bearer)
        .json(json!({ "current_password": "password", "new_password": "NewPassword123!" }))
        .await
        .assert_forbidden();

    let second = public_api::create_token(firm.id, admin.id, "Second", &["cases:read".to_string()], None).await?;
    assert_pat_rate_limits(&app, &bearer, &format!("Bearer {}", second.plaintext)).await;
    Ok(())
}

async fn assert_pat_rate_limits(app: &Application, bearer: &str, bearer2: &str) {
    let rate_override = PublicApiRateLimitOverride::default();
    rate_override.set(2, 3);
    app.swap(rate_override);
    app.get("/api/v1/me").header("Authorization", bearer).await.assert_ok();
    app.get("/api/v1/me").header("Authorization", bearer).await.assert_ok();
    app.get("/api/v1/me")
        .header("Authorization", bearer)
        .await
        .assert_status(429);
    app.get("/api/v1/me").header("Authorization", bearer2).await.assert_ok();
    app.get("/api/v1/me")
        .header("Authorization", bearer2)
        .await
        .assert_status(429);
}

#[laravel::test]
async fn member_removal_revokes_personal_access_tokens(app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let collab_profile = seeded_profile("Collaborator").await?;
    let user = app::models::User::factory().create().await?;
    let membership = create!(FirmUser {
        firm_id: firm.id,
        user_id: user.id,
        profile_id: collab_profile.id,
        active: true,
    })
    .await?;

    let issued = public_api::create_token(firm.id, user.id, "Temp PAT", &["cases:read".to_string()], None).await?;
    app::services::member_removal::remove(membership.user_id, &membership, &Default::default()).await?;

    let row = PersonalAccessToken::find_or_fail(issued.token.id).await?;
    assert!(row.revoked_at.is_some());
    app.get("/api/v1/me")
        .header("Authorization", format!("Bearer {}", issued.plaintext))
        .await
        .assert_unauthorized();
    Ok(())
}

#[laravel::test]
async fn rotating_expired_pat_returns_422(app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    let issued = public_api::create_token(firm.id, admin.id, "Expired", &["cases:read".to_string()], Some(1)).await?;

    app.travel(2.days());
    app.post(format!("/adm/api/tokens/{}/rotate", issued.token.id))
        .acting_as(&admin)
        .json(json!({}))
        .await
        .assert_status(422);
    Ok(())
}

#[laravel::test]
async fn same_firm_non_admin_rotate_and_revoke_of_other_token_returns_404(app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    let other = member_with_permissions(&firm, &["law.cases.view"]).await?;
    let issued = public_api::create_token(firm.id, admin.id, "Admin Only", &["cases:read".to_string()], None).await?;

    app.post(format!("/adm/api/tokens/{}/rotate", issued.token.id))
        .acting_as(&other)
        .json(json!({}))
        .await
        .assert_not_found();
    app.delete(format!("/adm/api/tokens/{}", issued.token.id))
        .acting_as(&other)
        .json(json!({}))
        .await
        .assert_not_found();
    Ok(())
}

/// The nearest open deadline comes first, the closed ones last, and the answer says how many there are (#519).
#[laravel::test]
async fn a_long_list_of_deadlines_is_cut_from_the_closed_end(app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    let case = create!(LegalCase::factory() { firm_id: firm.id }).await?;
    let first = date(2027, 1, 4);
    for day in 0..101 {
        create!(Deadline::factory() {
            firm_id: firm.id,
            legal_case_id: case.id,
            fatal_deadline: first + day.days(),
            completed_at: Some(laravel::now().timestamp()),
        })
        .await?;
    }
    let mut open = Vec::new();
    for day in [20, 10] {
        let deadline = create!(Deadline::factory() {
            firm_id: firm.id,
            legal_case_id: case.id,
            fatal_deadline: date(2027, 12, 1) + day.days(),
        })
        .await?;
        open.insert(0, deadline.id);
    }
    let issued = public_api::create_token(firm.id, admin.id, "BI", &["deadlines:read".to_string()], None).await?;
    let body = app
        .get("/api/v1/deadlines")
        .header("Authorization", format!("Bearer {}", issued.plaintext))
        .await
        .json();
    assert_eq!(body["meta"], json!({ "total": 103, "limit": 100, "truncated": true }));
    assert_eq!(body["data"].as_array().map(Vec::len), Some(100));
    assert_eq!(
        [body["data"][0]["id"].as_i64(), body["data"][1]["id"].as_i64()],
        [Some(open[0]), Some(open[1])]
    );
    assert!(body["data"][2]["completed_at"].is_i64(), "then the closed ones");
    Ok(())
}
