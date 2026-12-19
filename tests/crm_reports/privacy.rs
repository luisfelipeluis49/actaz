use app::models::profile::FirmUser;
use app::models::{Contact, Firm, Profile, User};
use app::services::crm_retention::{request_erasure, sweep_firm};
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil::date;

use super::{PATH, Retained, Spec, aggregate, membership, opportunity, seed, user};

/// Firm isolation: another firm's live opportunities and retained aggregates never reach this report.
#[laravel::test]
async fn other_firms_are_never_counted(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = user("admin").await?;
    let other = create!(Firm::factory() {}).await?.id;
    let won = || Spec::new("won", "manual", "2027-06-10 12:00+00", "2027-06-11 12:00+00");
    opportunity(firm_id, won()).await?;
    for _ in 0..2 {
        opportunity(other, won()).await?;
    }
    aggregate(other, Retained::won("2027-06-01", "manual", None, 3)).await?;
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
    let firm_id = seed().await?;
    let admin = user("admin").await?;
    let contact_id = seed_secret_lost_lead(firm_id).await?;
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
    assert_props_expose_no_contact_data(&inertia_props(&body), contact_id);
    Ok(())
}

async fn seed_secret_lost_lead(firm_id: i64) -> laravel::Result<i64> {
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
    Ok(contact_id)
}

fn assert_props_expose_no_contact_data(props: &serde_json::Value, contact_id: i64) {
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
}

/// Without `de` and `ate`, the report covers the last twelve months, including the current month.
#[laravel::test]
async fn defaults_to_the_last_twelve_months(app: Application) -> laravel::Result<()> {
    seed().await?;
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
    let firm_id = seed().await?;
    let admin = user("admin").await?;
    let outsider_membership = seed_outsider_membership().await?;
    aggregate(
        firm_id,
        Retained::won("2027-08-01", "manual", Some(outsider_membership), 2),
    )
    .await?;
    aggregate(firm_id, Retained::won("2027-08-01", "manual", Some(999_999_999), 1)).await?;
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

/// A member of another firm, whose name and email must never reach this firm's report.
async fn seed_outsider_membership() -> laravel::Result<i64> {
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
    Ok(create!(FirmUser {
        firm_id: other.id,
        user_id: outsider.id,
        profile_id: profile.id,
        active: true,
    })
    .await?
    .id)
}

/// Retention path: live opportunities are counted once, before and after erasure. A retention-closed open
/// opportunity turns into a lost one with its forced reason (`sem_retorno` after no reply, `outro` after an
/// erasure request).
#[laravel::test]
async fn retention_erasure_is_counted_once(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = user("admin").await?;
    let admin_member = membership(firm_id, "admin").await?;
    let spec = |status: &'static str| Spec {
        responsible: Some(admin_member),
        ..Spec::new(status, "manual", "2027-03-15 12:00+00", "2027-03-15 12:00+00")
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
    assert_both_leads_lost_with_forced_reasons(&app, &admin, &report).await;
    Ok(())
}

async fn assert_both_leads_lost_with_forced_reasons(app: &Application, admin: &User, report: &str) {
    app.get(report)
        .acting_as(admin)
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
