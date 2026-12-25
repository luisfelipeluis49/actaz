//! The IP address and browser name of a website consent end after six months (#510; LGPD art. 7º IX with art. 10).
//! The consent evidence stays, and the database still refuses every other change.

use super::firm;
use app::models::{Contact, Firm};
use app::services::retention::{self, with_erasure};
use laravel::db::{self, AssertSqlSafe};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil;

/// Six months before this day is 2027-03-15.
const TODAY: civil::Date = civil::date(2027, 9, 15);
/// Submitted one day more than six months before `TODAY`, in the last second of the day in São Paulo.
const PAST: &str = "2027-03-14T23:59:59-03:00";
/// Exactly six months: the last day the values are kept.
const LAST_DAY: &str = "2027-03-15T00:00:00-03:00";
/// Submitted one day less than six months before `TODAY`.
const WITHIN: &str = "2027-03-16T12:00:00-03:00";

struct Seed {
    firm_id: i64,
    contact_id: i64,
}

impl Seed {
    async fn of(firm_id: i64) -> laravel::Result<Self> {
        let contact = create!(Contact::factory() { firm_id: firm_id }).await?;
        Ok(Self {
            firm_id,
            contact_id: contact.id,
        })
    }

    /// `copies` consents submitted at `recorded_at` with these two values; returns the id of one of them.
    async fn consents(
        &self,
        recorded_at: &str,
        ip: Option<&str>,
        agent: Option<&str>,
        copies: i64,
    ) -> laravel::Result<i64> {
        let (firm_id, contact_id) = (self.firm_id, self.contact_id);
        Ok(db::query!(
            "INSERT INTO contact_consents (firm_id, contact_id, purpose, status, text_version, text_hash,
                 recorded_at, channel, ip_address, user_agent)
             SELECT {firm_id}, {contact_id}, 'newsletter', 'active', 'test.v1', repeat('a', 64),
                 {recorded_at}::timestamptz, 'website_form', {ip}, {agent}
             FROM generate_series(1, {copies}) RETURNING id"
        )
        .scalar::<i64>()
        .await?
        .expect("inserted consent"))
    }

    async fn consent(&self, recorded_at: &str) -> laravel::Result<i64> {
        self.consents(recorded_at, Some("sealed-ip"), Some("sealed-agent"), 1)
            .await
    }
}

/// Everything of the row but the two values.
async fn evidence(id: i64) -> laravel::Result<serde_json::Value> {
    Ok(
        db::query!("SELECT to_jsonb(c) - 'ip_address' - 'user_agent' FROM contact_consents c WHERE id = {id}")
            .scalar::<serde_json::Value>()
            .await?
            .expect("consent"),
    )
}

/// How many of the two values the row still holds.
async fn values_left(id: i64) -> laravel::Result<i32> {
    Ok(
        db::query!("SELECT num_nonnulls(ip_address, user_agent) FROM contact_consents WHERE id = {id}")
            .scalar::<i32>()
            .await?
            .expect("consent"),
    )
}

#[laravel::test]
async fn erases_both_values_after_six_months_for_every_firm(_: Application) -> laravel::Result<()> {
    let ours = Seed::of(firm().await?.id).await?;
    let theirs = Seed::of(create!(Firm::factory() {}).await?.id).await?;
    let past = [ours.consent(PAST).await?, theirs.consent(PAST).await?];
    let kept = [ours.consent(LAST_DAY).await?, theirs.consent(WITHIN).await?];
    let only_agent = ours.consents(PAST, None, Some("sealed-agent"), 1).await?;
    let before = evidence(past[0]).await?;

    assert_eq!(retention::purge(TODAY).await?.consent_origins_erased, 3);

    for id in past.into_iter().chain([only_agent]) {
        assert_eq!(values_left(id).await?, 0);
    }
    for id in kept {
        assert_eq!(values_left(id).await?, 2);
    }
    assert_eq!(evidence(past[0]).await?, before);
    assert_eq!(retention::purge(TODAY).await?.consent_origins_erased, 0);
    Ok(())
}

#[laravel::test]
async fn erases_more_rows_than_one_batch(_: Application) -> laravel::Result<()> {
    let seed = Seed::of(firm().await?.id).await?;
    seed.consents(PAST, Some("sealed-ip"), Some("sealed-agent"), 1_001)
        .await?;

    assert_eq!(retention::purge(TODAY).await?.consent_origins_erased, 1_001);
    assert_eq!(retention::purge(TODAY).await?.consent_origins_erased, 0);
    Ok(())
}

/// Runs `statement` in a transaction of its own.
async fn run(statement: &str) -> laravel::Result<()> {
    let statement = AssertSqlSafe(statement.to_owned());
    db::transaction(async |tx| tx.query(statement).statement().await).await?;
    Ok(())
}

/// The guard stops `statement`, also with the erasure setting of the job.
async fn refused_during_erasure(statement: String) {
    let outcome = with_erasure(async || run(&statement).await).await;
    let error = outcome.expect_err(&statement).to_string();
    assert!(error.contains("append-only"), "{statement}: {error}");
}

#[laravel::test]
async fn refuses_every_other_change(_: Application) -> laravel::Result<()> {
    let seed = Seed::of(firm().await?.id).await?;
    let id = seed.consent(PAST).await?;
    let before = evidence(id).await?;
    let clear = format!("UPDATE contact_consents SET ip_address = NULL, user_agent = NULL WHERE id = {id}");

    // Without the erasure setting of the job, even the erasure itself is refused.
    let error = run(&clear).await.expect_err("no setting").to_string();
    assert!(error.contains("append-only"), "{error}");

    for change in [
        "ip_address = NULL",
        "user_agent = NULL",
        "ip_address = NULL, user_agent = NULL, text_version = 'edited'",
        "ip_address = 'other', user_agent = NULL",
        "text_version = 'edited'",
    ] {
        refused_during_erasure(format!("UPDATE contact_consents SET {change} WHERE id = {id}")).await;
    }
    refused_during_erasure(format!("DELETE FROM contact_consents WHERE id = {id}")).await;
    refused_during_erasure("TRUNCATE contact_consents CASCADE".to_owned()).await;

    assert_eq!(values_left(id).await?, 2);
    assert_eq!(evidence(id).await?, before);
    Ok(())
}

/// A contact merge may move a consent to the other contact and change nothing else.
#[laravel::test]
async fn a_merge_changes_only_the_contact(_: Application) -> laravel::Result<()> {
    let seed = Seed::of(firm().await?.id).await?;
    let id = seed.consent(WITHIN).await?;

    let outcome = db::transaction(async |_| {
        run("SET LOCAL actaz.crm_merge = 'on'").await?;
        run(&format!(
            "UPDATE contact_consents SET text_version = 'edited' WHERE id = {id}"
        ))
        .await
    })
    .await;

    let error = outcome.expect_err("merge").to_string();
    assert!(error.contains("append-only"), "{error}");
    Ok(())
}
