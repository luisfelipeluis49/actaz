//! The import cannot search for the publications of a case whose number no key opens, so people have to know of it.

use app::models::CaseMember;
use app::services::publications::freshness::unsearched_cases;

use super::*;

async fn set_state(case: &LegalCase, case_type: &str, status: &str) -> laravel::Result<()> {
    db::query!("UPDATE legal_cases SET case_type = {case_type}, status = {status} WHERE id = {case.id}")
        .update()
        .await?;
    Ok(())
}

#[laravel::test]
async fn only_cases_that_the_import_should_search_for_are_counted(_: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (case, _) = unreadable_case(&office).await?;
    let mut readable = create!(LegalCase::factory() {
        firm_id: office.firm.id,
        title: "Cobrança",
        case_number: Some("0001234-32.2023.5.02.0001".to_owned()),
    })
    .await?;
    readable.seal(office.admin.id).await?;
    let states = [
        ("judicial", "active", 1),
        ("judicial", "suspended", 1),
        ("judicial", "closed", 0),
        ("extrajudicial", "active", 0),
    ];
    for (case_type, status, expected) in states {
        set_state(&case, case_type, status).await?;
        let counted = unsearched_cases(office.admin.id, office.firm.id).await?;
        assert_eq!(counted, expected, "{case_type} {status}");
    }
    Ok(())
}

/// The number says that such a case exists, so it counts only what the person may open.
#[laravel::test]
async fn the_warning_tells_nobody_of_a_case_that_they_may_not_see(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (case, _) = unreadable_case(&office).await?;
    let warned = async |user: &User, count: usize| {
        let inbox = app.get("/erp/juridico/publicacoes").acting_as(user).await;
        inbox.assert_ok().assert_inertia().equals("unsearched_cases", count);
        let home = app.get("/erp").acting_as(user).await;
        home.assert_ok()
            .assert_inertia()
            .equals("publication_ops.unsearched_cases", count);
    };
    warned(&office.admin, 1).await;
    warned(&office.lawyer, 0).await;
    CaseMember::add(office.firm.id, case.id, office.lawyer.id, Some(office.admin.id)).await?;
    warned(&office.lawyer, 1).await;
    Ok(())
}
