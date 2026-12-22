//! The redaction rule of a list of runs against the rule for one case that the tools use (#393, ADR 0083).

use super::seed::{Links, seed_run, seed_session};
use super::tools::agent_only_user;
use super::{seeded_user, setup_firm_and_admin};
use app::models::{BreakGlassRequest, Firm, FirmUser, LEVEL_CONFIDENCIAL, LegalCase, User};
use app::services::agent_run_access::run_has_inaccessible_case;
use app::services::agent_runtime::{CaseAccess, resolve_case};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

async fn case_at(firm_id: i64, level: &str, responsible_user_id: Option<i64>) -> laravel::Result<LegalCase> {
    create!(LegalCase::factory() {
        firm_id: firm_id,
        confidentiality_level: level.to_string(),
        responsible_user_id: responsible_user_id,
    })
    .await
}

/// A sealed case with `member` on its allow-list.
async fn sealed_case(firm_id: i64, member: &User, strict: bool) -> laravel::Result<LegalCase> {
    let mut case = case_at(firm_id, "normal", None).await?;
    case.seal(member.id).await?;
    update!(case { strict_seal: strict }).await?;
    Ok(case)
}

/// A confidential case that an approved break-glass request opens for `requester`.
async fn case_behind_glass(firm_id: i64, requester: &User) -> laravel::Result<LegalCase> {
    let case = case_at(firm_id, LEVEL_CONFIDENCIAL, None).await?;
    create!(BreakGlassRequest {
        firm_id: firm_id,
        legal_case_id: case.id,
        requester_user_id: requester.id,
        justification_encrypted: "Audiência em uma hora.".to_string(),
        status: "approved".to_string(),
        expires_at: Some(laravel::now().timestamp() + 1.hour()),
        revision: 1,
    })
    .await?;
    Ok(case)
}

/// An administrator who was suspended while the membership is still flagged as active.
async fn suspended_administrator(firm_id: i64, profile_id: i64) -> laravel::Result<User> {
    let user = create!(User::factory() {}).await?;
    create!(FirmUser {
        firm_id: firm_id,
        user_id: user.id,
        profile_id: profile_id,
        active: true,
        status: "suspenso".to_string(),
    })
    .await?;
    Ok(user)
}

#[laravel::test]
async fn a_run_is_restricted_exactly_when_resolve_case_does_not_open_its_case(_: Application) -> laravel::Result<()> {
    let (firm, admin, admin_profile) = setup_firm_and_admin().await?;
    let lawyer = seeded_user("autonomo@gammarogoncalves.com.br").await?;
    let supervised = seeded_user("supervisionado@gammarogoncalves.com.br").await?;
    let collaborator = seeded_user("colaborador@gammarogoncalves.com.br").await?;
    let assistant_only = agent_only_user(firm.id, "Só Assistente").await?;
    let suspended = suspended_administrator(firm.id, admin_profile.id).await?;
    let other_firm = create!(Firm::factory() {}).await?;
    let plain = case_at(firm.id, "normal", None).await?.id;
    let led = case_at(firm.id, LEVEL_CONFIDENCIAL, Some(lawyer.id)).await?.id;
    let behind_glass = case_behind_glass(firm.id, &supervised).await?.id;
    let cases = [
        plain,
        led,
        behind_glass,
        sealed_case(firm.id, &lawyer, false).await?.id,
        sealed_case(firm.id, &lawyer, true).await?.id,
        case_at(other_firm.id, "normal", None).await?.id,
    ];

    let mut opened = Vec::new();
    for user in [&admin, &lawyer, &supervised, &collaborator, &assistant_only, &suspended] {
        let run = seed_run(&seed_session(firm.id, user.id, Links::default()).await?, "completed").await?;
        for case_id in cases {
            let open = matches!(resolve_case(user, firm.id, case_id).await?, CaseAccess::Open(_));
            let restricted = run_has_inaccessible_case(user, firm.id, None, Some(case_id), run.id, &[]).await?;
            assert_eq!(restricted, !open, "{} and case {case_id}", user.email);
            opened.extend(open.then_some((user.id, case_id)));
        }
    }
    for expected in [(admin.id, plain), (lawyer.id, led), (supervised.id, behind_glass)] {
        assert!(opened.contains(&expected), "{expected:?} in {opened:?}");
    }
    let shut_out = |user_id: i64| opened.iter().all(|(opener, _)| *opener != user_id);
    assert!(shut_out(assistant_only.id) && shut_out(suspended.id));
    Ok(())
}
