use app::models::profile::FirmUser;
use app::models::{Contact, Firm, Profile, User};
use app::services::crm_reports::conversion_bp;
use app::services::crm_retention::{request_erasure, sweep_firm};
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil::date;

const PATH: &str = "/erp/crm/relatorios";

async fn seed(app: &Application) -> laravel::Result<i64> {
    app.seed(app::seeders::database).await;
    Ok(Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?
        .id)
}

async fn user(login: &str) -> laravel::Result<User> {
    User::query()
        .filter(User::email.eq(format!("{login}@gammarogoncalves.com.br")))
        .first_or_fail()
        .await
}

/// The membership id of a seeded user in one firm (the responsible member of an opportunity).
async fn membership(firm_id: i64, login: &str) -> laravel::Result<i64> {
    let email = format!("{login}@gammarogoncalves.com.br");
    Ok(query!(
        "SELECT fu.id FROM firm_user fu JOIN users u ON u.id = fu.user_id
         WHERE fu.firm_id = {firm_id} AND u.email = {email}"
    )
    .scalar::<i64>()
    .await?
    .unwrap())
}

struct Spec<'a> {
    status: &'a str,
    area: &'a str,
    created: &'a str,
    /// `won_at` or `lost_at`; ignored for open opportunities.
    decided: &'a str,
    responsible: Option<i64>,
    reason: Option<&'a str>,
    source: &'a str,
}

/// Inserts a contact and one opportunity in the firm's stage of the matching kind.
async fn opportunity(firm_id: i64, spec: Spec<'_>) -> laravel::Result<i64> {
    let contact = create!(Contact::factory() { firm_id: firm_id, name: "Pessoa de Teste" })
        .await?
        .id;
    let Spec {
        status,
        area,
        created,
        decided,
        responsible,
        reason,
        source,
    } = spec;
    query!(
        "UPDATE contacts SET source = {source}, created_at = {created}::timestamptz
         WHERE firm_id = {firm_id} AND id = {contact}"
    )
    .update()
    .await?;
    Ok(query!(
        "INSERT INTO opportunities (firm_id, contact_id, title, stage_id, practice_area, status,
                                    responsible_member_id, created_at, won_at, lost_at, loss_reason)
         SELECT {firm_id}, {contact}, 'Atendimento de teste', id, {area}, kind, {responsible},
                {created}::timestamptz,
                CASE WHEN kind = 'won' THEN {decided}::timestamptz END,
                CASE WHEN kind = 'lost' THEN {decided}::timestamptz END,
                CASE WHEN kind = 'lost' THEN {reason} END
         FROM funnel_stages WHERE firm_id = {firm_id} AND kind = {status}
         ORDER BY position LIMIT 1
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap())
}

/// A retained row as retention writes it when a lead is erased (no opportunity id, no contact data).
struct Retained<'a> {
    month: &'a str,
    area: &'a str,
    source: Option<&'a str>,
    outcome: &'a str,
    reason: Option<&'a str>,
    assignee: Option<i64>,
    count: i64,
}

async fn aggregate(firm_id: i64, row: Retained<'_>) -> laravel::Result<()> {
    let Retained {
        month,
        area,
        source,
        outcome,
        reason,
        assignee,
        count,
    } = row;
    query!(
        "INSERT INTO crm_funnel_aggregates (firm_id, period_month, practice_area, source_channel, outcome,
                                            loss_reason, assignee_membership_id, count)
         VALUES ({firm_id}, {month}::date, {area}, {source}, {outcome}, {reason}, {assignee}, {count})"
    )
    .insert()
    .await?;
    Ok(())
}

/// Admin-only: administrators get the page, every other profile gets 403, and guests are sent to log in.
/// LGPD arts. 6º, 12 and 16 IV; CED art. 42 IV (CRM rule 15).
#[laravel::test]
async fn reports_are_admin_only(app: Application) -> laravel::Result<()> {
    seed(&app).await?;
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
    let firm_id = seed(&app).await?;
    let admin = user("admin").await?;
    let admin_member = membership(firm_id, "admin").await?;
    let name = query!("SELECT name FROM users WHERE id = {admin.id}")
        .scalar::<String>()
        .await?
        .unwrap();
    for _ in 0..2 {
        opportunity(
            firm_id,
            Spec {
                status: "won",
                area: "civel",
                created: "2027-03-10 12:00+00",
                decided: "2027-03-20 12:00+00",
                responsible: Some(admin_member),
                reason: None,
                source: "whatsapp",
            },
        )
        .await?;
    }
    opportunity(
        firm_id,
        Spec {
            status: "lost",
            area: "civel",
            created: "2027-03-10 12:00+00",
            decided: "2027-03-21 12:00+00",
            responsible: Some(admin_member),
            reason: Some("preco"),
            source: "whatsapp",
        },
    )
    .await?;
    opportunity(
        firm_id,
        Spec {
            status: "open",
            area: "civel",
            created: "2027-03-11 12:00+00",
            decided: "2027-03-11 12:00+00",
            responsible: Some(admin_member),
            reason: None,
            source: "whatsapp",
        },
    )
    .await?;
    let retained = Retained {
        month: "2027-03-01",
        area: "civel",
        source: Some("whatsapp"),
        outcome: "won",
        reason: None,
        assignee: Some(admin_member),
        count: 3,
    };
    aggregate(firm_id, retained).await?;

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

/// The cohort is the creation month: created in January and won in March counts in January.
#[laravel::test]
async fn cohort_is_the_creation_month(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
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
    let firm_id = seed(&app).await?;
    let admin = user("admin").await?;
    for created in ["2027-02-28 12:00+00", "2027-03-01 02:30+00"] {
        opportunity(
            firm_id,
            Spec {
                status: "won",
                area: "civel",
                created,
                decided: created,
                responsible: None,
                reason: None,
                source: "website_form",
            },
        )
        .await?;
    }
    opportunity(
        firm_id,
        Spec {
            status: "lost",
            area: "trabalhista",
            created: "2027-04-01 12:00+00",
            decided: "2027-04-02 12:00+00",
            responsible: None,
            reason: Some("concorrencia"),
            source: "whatsapp",
        },
    )
    .await?;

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
    app.get(format!("{PATH}?de=2027-02&ate=2027-04&area=trabalhista"))
        .acting_as(&admin)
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
    app.get(format!("{PATH}?de=2027-02&ate=2027-04&canal=whatsapp"))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("report.totals.created", 1);
    Ok(())
}

/// Invalid filters answer 422 with pt-BR messages on the offending field. Browsers are redirected back with the
/// same errors instead (standard Laravel validation behaviour for web requests).
#[laravel::test]
async fn invalid_filters_answer_422(app: Application) -> laravel::Result<()> {
    seed(&app).await?;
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
    seed(&app).await?;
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
    let firm_id = seed(&app).await?;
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

/// Firm isolation: another firm's live opportunities and retained aggregates never reach this report.
#[laravel::test]
async fn other_firms_are_never_counted(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    let admin = user("admin").await?;
    let other = create!(Firm::factory() {}).await?.id;
    opportunity(
        firm_id,
        Spec {
            status: "won",
            area: "civel",
            created: "2027-06-10 12:00+00",
            decided: "2027-06-11 12:00+00",
            responsible: None,
            reason: None,
            source: "manual",
        },
    )
    .await?;
    for _ in 0..2 {
        opportunity(
            other,
            Spec {
                status: "won",
                area: "civel",
                created: "2027-06-10 12:00+00",
                decided: "2027-06-11 12:00+00",
                responsible: None,
                reason: None,
                source: "manual",
            },
        )
        .await?;
    }
    aggregate(
        other,
        Retained {
            month: "2027-06-01",
            area: "civel",
            source: Some("manual"),
            outcome: "won",
            reason: None,
            assignee: None,
            count: 3,
        },
    )
    .await?;
    app.get(format!("{PATH}?de=2027-06&ate=2027-06"))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals(
            "report.totals",
            json!({"created": 1, "won": 1, "lost": 0, "open": 0, "conversion_bp": 10000}),
        );
    Ok(())
}

/// Privacy: the rendered page holds no contact name, email, phone, subject, description, opportunity title or
/// contact id. The check parses the page's JSON props, so an id is compared as a number and never as text.
/// LGPD arts. 6º and 12; CED art. 42 IV.
#[laravel::test]
async fn contact_data_never_reaches_the_page(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    let admin = user("admin").await?;
    let secret = create!(Contact::factory() {
        firm_id: firm_id,
        name: "Zeferino Quimbundo",
        email: "zeferino.quimbundo@example.test",
        phone: "+55 11 90000-1234",
    })
    .await?;
    let contact_id = secret.id;
    let subject = laravel::crypt::encrypt_string("Assunto Confidencial Distintivo")?;
    let description = laravel::crypt::encrypt_string("Descricao Sigilosa Distintiva")?;
    query!(
        "UPDATE contacts SET created_at = '2027-07-01 12:00+00', subject = {subject}, description = {description}
         WHERE firm_id = {firm_id} AND id = {contact_id}"
    )
    .update()
    .await?;
    query!(
        "INSERT INTO opportunities (firm_id, contact_id, title, stage_id, practice_area, status, created_at, lost_at, loss_reason)
         SELECT {firm_id}, {contact_id}, 'Caso Quimbundo Confidencial', id, 'civel', 'lost',
                '2027-07-01 12:00+00', '2027-07-02 12:00+00', 'preco'
         FROM funnel_stages WHERE firm_id = {firm_id} AND kind = 'lost' ORDER BY position LIMIT 1"
    )
    .insert()
    .await?;
    let body = app
        .get(format!("{PATH}?de=2027-07&ate=2027-07"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .text()
        .to_owned();
    for needle in [
        "Zeferino",
        "Quimbundo",
        "zeferino",
        "example.test",
        "90000-1234",
        "Confidencial",
        "Distintivo",
        "Sigilosa",
    ] {
        assert!(!body.contains(needle), "report leaked {needle}");
    }
    let props = inertia_props(&body);
    assert_eq!(props["component"], "Erp/Crm/Reports");
    let mut numbers = Vec::new();
    let mut keys = Vec::new();
    walk(&props["props"]["report"], &mut numbers, &mut keys);
    walk(&props["props"]["filters"], &mut numbers, &mut keys);
    assert!(
        !numbers.contains(&contact_id),
        "contact id {contact_id} is in the report props"
    );
    for forbidden in [
        "id",
        "contact_id",
        "contact",
        "email",
        "phone",
        "subject",
        "description",
        "title",
        "membership_id",
    ] {
        assert!(
            !keys.iter().any(|key| key == forbidden),
            "report props expose key {forbidden}"
        );
    }
    Ok(())
}

/// Without `de` and `ate`, the report covers the last twelve months, including the current month.
#[laravel::test]
async fn defaults_to_the_last_twelve_months(app: Application) -> laravel::Result<()> {
    seed(&app).await?;
    let admin = user("admin").await?;
    let today = app::services::retention::today()?;
    let ate = format!("{:04}-{:02}", today.year(), today.month());
    let index = i32::from(today.year()) * 12 + i32::from(today.month()) - 1 - 11;
    let de = format!("{:04}-{:02}", index.div_euclid(12), index.rem_euclid(12) + 1);
    app.get(PATH)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("filters", json!({"de": de, "ate": ate, "area": null, "canal": null}))
        .has_count("report.by_month", 12);
    Ok(())
}

/// Another firm's membership id on a retained row must not reveal that firm's member: it shows as the removed row,
/// and the other firm's user name never appears. Removed rows merge into one row.
#[laravel::test]
async fn foreign_membership_ids_show_as_one_removed_row(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    let admin = user("admin").await?;
    let other = create!(Firm::factory() {}).await?;
    let profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first()
        .await?
        .expect("admin profile");
    let outsider = create!(User::factory() {
        name: "Advogada Externa Distintiva",
        email: "externa.distintiva@outro.com.br",
    })
    .await?;
    let outsider_membership = create!(FirmUser {
        firm_id: other.id,
        user_id: outsider.id,
        profile_id: profile.id,
        active: true,
    })
    .await?
    .id;
    aggregate(
        firm_id,
        Retained {
            month: "2027-08-01",
            area: "civel",
            source: Some("manual"),
            outcome: "won",
            reason: None,
            assignee: Some(outsider_membership),
            count: 2,
        },
    )
    .await?;
    aggregate(
        firm_id,
        Retained {
            month: "2027-08-01",
            area: "civel",
            source: Some("manual"),
            outcome: "won",
            reason: None,
            assignee: Some(999_999_999),
            count: 1,
        },
    )
    .await?;
    let body = app
        .get(format!("{PATH}?de=2027-08&ate=2027-08"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .text()
        .to_owned();
    let props = inertia_props(&body);
    assert_eq!(
        props["props"]["report"]["by_lawyer"],
        json!([{"kind": "removed", "name": null, "won": 3, "lost": 0, "conversion_bp": 10000}])
    );
    assert!(!body.contains("Advogada Externa"), "another firm's member name leaked");
    assert!(
        !body.contains("externa.distintiva"),
        "another firm's member email leaked"
    );
    Ok(())
}

/// Retention path: live opportunities are counted once, before and after erasure. A retention-closed open
/// opportunity turns into a lost one with its forced reason (`sem_retorno` after no reply, `outro` after an
/// erasure request).
#[laravel::test]
async fn retention_erasure_is_counted_once(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    let admin = user("admin").await?;
    let admin_member = membership(firm_id, "admin").await?;
    let spec = |status: &'static str| Spec {
        status,
        area: "civel",
        created: "2027-03-15 12:00+00",
        decided: "2027-03-15 12:00+00",
        responsible: Some(admin_member),
        reason: None,
        source: "manual",
    };
    opportunity(firm_id, spec("won")).await?;
    opportunity(firm_id, spec("open")).await?;
    let requested = opportunity(firm_id, spec("open")).await?;
    let report = format!("{PATH}?de=2027-03&ate=2027-03");

    app.get(&report).acting_as(&admin).await.assert_inertia().equals(
        "report.totals",
        json!({"created": 3, "won": 1, "lost": 0, "open": 2, "conversion_bp": 10000}),
    );

    // Erasure request on one open lead (no conflict evidence): counted as lost with the forced reason `outro`.
    let erased_contact = query!("SELECT contact_id FROM opportunities WHERE firm_id = {firm_id} AND id = {requested}")
        .scalar::<i64>()
        .await?
        .unwrap();
    assert!(request_erasure(firm_id, erased_contact, admin.id).await?);
    app.get(&report).acting_as(&admin).await.assert_inertia().equals(
        "report.totals",
        json!({"created": 3, "won": 1, "lost": 1, "open": 1, "conversion_bp": 5000}),
    );

    // Retention sweep on the six-month date: the remaining open lead had no reply, so it is closed as `sem_retorno`.
    assert!(sweep_firm(firm_id, date(2027, 9, 15)).await? >= 1);
    app.get(&report)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals(
            "report.totals",
            json!({"created": 3, "won": 1, "lost": 2, "open": 0, "conversion_bp": 3333 }),
        )
        .equals(
            "report.by_loss_reason",
            json!([
                {"loss_reason": "sem_retorno", "count": 1},
                {"loss_reason": "outro", "count": 1},
            ]),
        );
    Ok(())
}

/// Pulls the Inertia page object out of the HTML root view: `<script data-page="app" type="application/json">`.
fn inertia_props(body: &str) -> serde_json::Value {
    let marker = "<script data-page=\"app\" type=\"application/json\">";
    let start = body.find(marker).expect("data-page script") + marker.len();
    let end = start + body[start..].find("</script>").expect("end of data-page script");
    serde_json::from_str(&body[start..end]).expect("page json")
}

/// Collects every number and every object key in a JSON value.
fn walk(value: &serde_json::Value, numbers: &mut Vec<i64>, keys: &mut Vec<String>) {
    match value {
        serde_json::Value::Number(number) => numbers.extend(number.as_i64()),
        serde_json::Value::Array(items) => items.iter().for_each(|item| walk(item, numbers, keys)),
        serde_json::Value::Object(map) => {
            for (key, item) in map {
                keys.push(key.clone());
                walk(item, numbers, keys);
            }
        }
        _ => {}
    }
}
