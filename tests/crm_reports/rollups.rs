use app::models::User;
use app::services::crm_reports::conversion_bp;
use laravel::db::query;
use laravel::testing::prelude::*;

use super::{PATH, Retained, Spec, aggregate, membership, opportunity, seed, user};

/// Admin-only: administrators get the page, every other profile gets 403, and guests are sent to log in.
/// LGPD arts. 6º, 12 and 16 IV; CED art. 42 IV (CRM rule 15).
#[laravel::test]
async fn reports_are_admin_only(app: Application) -> laravel::Result<()> {
    seed().await?;
    app.get(PATH).await.assert_redirect();
    let admin = user("admin").await?;
    app.get(PATH)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Crm/Reports");
    for login in ["autonomo", "supervisionado", "colaborador"] {
        let member = user(login).await?;
        app.get(PATH).acting_as(&member).await.assert_forbidden();
    }
    Ok(())
}

/// Live opportunities and retained aggregates add up for the same dimensions (issue #38 spec item 2).
#[laravel::test]
async fn live_and_retained_rows_sum_per_dimension(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = user("admin").await?;
    let admin_member = membership(firm_id, "admin").await?;
    let name = query!("SELECT name FROM users WHERE id = {admin.id}")
        .scalar::<String>()
        .await?
        .unwrap();
    seed_march_outcomes(firm_id, admin_member).await?;
    aggregate(firm_id, Retained::won("2027-03-01", "whatsapp", Some(admin_member), 3)).await?;

    app.get(format!("{PATH}?de=2027-03&ate=2027-03"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals(
            "report.totals",
            json!({"created": 7, "won": 5, "lost": 1, "open": 1, "conversion_bp": 8333}),
        )
        .equals(
            "report.by_lawyer",
            json!([{"kind": "member", "name": name, "won": 5, "lost": 1, "conversion_bp": 8333}]),
        )
        .equals(
            "report.by_area",
            json!([{"area": "civel", "created": 7, "won": 5, "lost": 1, "conversion_bp": 8333}]),
        )
        .equals("report.by_loss_reason", json!([{"loss_reason": "preco", "count": 1}]))
        .equals(
            "report.by_channel",
            json!([{"channel": "whatsapp", "created": 7, "won": 5, "lost": 1, "conversion_bp": 8333}]),
        );
    Ok(())
}

/// Two won, one lost and one open WhatsApp opportunity, all owned by the admin.
async fn seed_march_outcomes(firm_id: i64, admin_member: i64) -> laravel::Result<()> {
    let owned = |spec: Spec<'static>| Spec {
        responsible: Some(admin_member),
        ..spec
    };
    for _ in 0..2 {
        let won = Spec::new("won", "whatsapp", "2027-03-10 12:00+00", "2027-03-20 12:00+00");
        opportunity(firm_id, owned(won)).await?;
    }
    let lost = Spec {
        reason: Some("preco"),
        ..Spec::new("lost", "whatsapp", "2027-03-10 12:00+00", "2027-03-21 12:00+00")
    };
    opportunity(firm_id, owned(lost)).await?;
    let open = Spec::new("open", "whatsapp", "2027-03-11 12:00+00", "2027-03-11 12:00+00");
    opportunity(firm_id, owned(open)).await?;
    Ok(())
}

/// The cohort is the creation month: created in January and won in March counts in January.
#[laravel::test]
async fn cohort_is_the_creation_month(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = user("admin").await?;
    opportunity(
        firm_id,
        Spec {
            status: "won",
            area: "civel",
            created: "2027-01-10 12:00+00",
            decided: "2027-03-05 12:00+00",
            responsible: None,
            reason: None,
            source: "manual",
        },
    )
    .await?;
    app.get(format!("{PATH}?de=2027-01&ate=2027-03"))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals(
            "report.by_month",
            json!([
                {"month": "2027-01", "created": 1, "won": 1, "lost": 0},
                {"month": "2027-02", "created": 0, "won": 0, "lost": 0},
                {"month": "2027-03", "created": 0, "won": 0, "lost": 0},
            ]),
        );
    Ok(())
}

/// Filters: practice area and channel narrow the report, and both month ends are inclusive. Months are judged in
/// America/Sao_Paulo, so 2027-03-01 02:30 UTC is still February.
#[laravel::test]
async fn filters_narrow_and_month_bounds_are_inclusive(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = user("admin").await?;
    for created in ["2027-02-28 12:00+00", "2027-03-01 02:30+00"] {
        opportunity(firm_id, Spec::new("won", "website_form", created, created)).await?;
    }
    let lost = Spec {
        area: "trabalhista",
        reason: Some("concorrencia"),
        ..Spec::new("lost", "whatsapp", "2027-04-01 12:00+00", "2027-04-02 12:00+00")
    };
    opportunity(firm_id, lost).await?;

    app.get(format!("{PATH}?de=2027-02&ate=2027-03"))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("report.totals.created", 2)
        .equals("report.by_month.0.created", 2);
    app.get(format!("{PATH}?de=2027-03&ate=2027-03"))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("report.totals.created", 0);
    assert_area_filter(&app, &admin).await;
    app.get(format!("{PATH}?de=2027-02&ate=2027-04&canal=whatsapp"))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("report.totals.created", 1);
    Ok(())
}

async fn assert_area_filter(app: &Application, admin: &User) {
    app.get(format!("{PATH}?de=2027-02&ate=2027-04&area=trabalhista"))
        .acting_as(admin)
        .await
        .assert_inertia()
        .equals(
            "report.totals",
            json!({"created": 1, "won": 0, "lost": 1, "open": 0, "conversion_bp": 0}),
        )
        .equals(
            "report.by_loss_reason",
            json!([{"loss_reason": "concorrencia", "count": 1}]),
        );
}

/// Invalid filters answer 422 with pt-BR messages on the offending field. Browsers are redirected back with the
/// same errors instead (standard Laravel validation behaviour for web requests).
#[laravel::test]
async fn invalid_filters_answer_422(app: Application) -> laravel::Result<()> {
    seed().await?;
    let admin = user("admin").await?;
    for (query, field) in [
        ("de=2027-13&ate=2027-12", "de"),
        ("de=2027-3&ate=2027-12", "de"),
        ("de=2027-+1&ate=2027-12", "de"),
        ("de=2027-01&ate=2027-+1", "ate"),
        ("de=2027-03&ate=2027-02", "ate"),
        ("de=2026-01&ate=2029-01", "de"),
        ("de=2027-01&ate=2027-01&area=bogus", "area"),
        ("de=2027-01&ate=2027-01&canal=fax", "canal"),
    ] {
        let body = app
            .get(format!("{PATH}?{query}"))
            .acting_as(&admin)
            .json(json!({}))
            .await
            .assert_status(422)
            .text()
            .to_owned();
        assert!(body.contains(&format!("\"{field}\"")), "{query}: {body}");
    }
    Ok(())
}

/// Exactly 36 months is allowed, which is the longest report.
#[laravel::test]
async fn thirty_six_months_is_the_longest_range(app: Application) -> laravel::Result<()> {
    seed().await?;
    let admin = user("admin").await?;
    app.get(format!("{PATH}?de=2025-01&ate=2027-12"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("report.by_month", 36);
    Ok(())
}

/// Rounding is half up on integer basis points; with no outcome the rate is null.
#[test]
fn conversion_rounds_half_up_and_is_null_without_outcomes() {
    assert_eq!(conversion_bp(1, 2), Some(3333));
    assert_eq!(conversion_bp(2, 1), Some(6667));
    assert_eq!(conversion_bp(1, 1), Some(5000));
    assert_eq!(conversion_bp(1, 7), Some(1250));
    assert_eq!(conversion_bp(0, 0), None);
}

/// Per-lawyer rows: an unassigned opportunity shows "Sem responsável" (no name) and a retained row that points at a
/// membership no longer in the firm shows as removed.
#[laravel::test]
async fn lawyer_rows_cover_unassigned_and_removed_members(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = user("admin").await?;
    opportunity(
        firm_id,
        Spec {
            status: "lost",
            area: "civel",
            created: "2027-05-10 12:00+00",
            decided: "2027-05-11 12:00+00",
            responsible: None,
            reason: Some("sem_retorno"),
            source: "manual",
        },
    )
    .await?;
    let retained = Retained {
        month: "2027-05-01",
        area: "civel",
        source: Some("manual"),
        outcome: "won",
        reason: None,
        assignee: Some(999_999_999),
        count: 1,
    };
    aggregate(firm_id, retained).await?;
    app.get(format!("{PATH}?de=2027-05&ate=2027-05"))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals(
            "report.by_lawyer",
            json!([
                {"kind": "removed", "name": null, "won": 1, "lost": 0, "conversion_bp": 10000},
                {"kind": "unassigned", "name": null, "won": 0, "lost": 1, "conversion_bp": 0},
            ]),
        );
    Ok(())
}

/// Somebody who left keeps their won and lost opportunities, under a name that says so (#519).
#[laravel::test]
async fn the_work_of_a_removed_member_stays_in_the_report(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = user("admin").await?;
    let lawyer = app::models::FirmUser::active_in_firm(user("autonomo").await?.id, firm_id)
        .await?
        .unwrap();
    let won = Spec {
        responsible: Some(lawyer.id),
        ..Spec::new("won", "manual", "2027-05-10 12:00+00", "2027-05-11 12:00+00")
    };
    opportunity(firm_id, won).await?;
    app::services::member_removal::remove(admin.id, &lawyer, &Default::default()).await?;

    let page = app
        .get(format!("{PATH}?de=2027-05&ate=2027-05"))
        .acting_as(&admin)
        .await
        .assert_inertia();
    let row = page
        .prop("report.by_lawyer")
        .map(|rows| rows[0].clone())
        .expect("a row");
    assert_eq!((&row["kind"], &row["won"]), (&json!("member"), &json!(1)));
    assert!(
        row["name"]
            .as_str()
            .unwrap_or_default()
            .starts_with("Usuário removido ("),
        "{row}"
    );
    Ok(())
}
