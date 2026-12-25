//! What the database refuses for agreed fees when a writer forgets a rule (#519).
use super::agreed_fees::{Scene, scene};
use super::*;

/// Puts an instalment on an invoice without the service, and without its lock.
async fn insert(invoice: i64, (case, part): (i64, i64), amount: i64) -> laravel::Result<()> {
    query!(
        "INSERT INTO invoice_items(firm_id,invoice_id,kind,description,amount_cents,reservation_active,fee_case_id,fee_instalment_id)
         SELECT firm_id,id,'honorario','x',{amount},true,{case},{part} FROM invoices WHERE id={invoice}"
    )
    .insert()
    .await?;
    Ok(())
}

/// A draft of this client with one hour of a case of its own.
async fn other_draft(s: &Scene, client_id: i64) -> laravel::Result<i64> {
    let case = create!(LegalCase::factory() { firm_id: s.firm.id, contact_id: Some(client_id) }).await?;
    let entry = approved_entry(s.firm.id, s.admin.id, case.id, 35_000).await?;
    let (firm, month) = (s.firm.id, "2027-03-01");
    invoicing::create_draft(firm, client_id, &[entry], month, false, None, None, s.admin.id).await
}

#[laravel::test]
async fn two_people_at_once_reserve_an_instalment_once(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.fixed(&[("2027-03-20", 600_000)]).await?;
    let due = s.due().await?;
    let fees = [due[0].0.as_str()];
    let (first, second) = tokio::join!(s.draft(&fees), s.draft(&fees));
    assert_eq!([first.is_ok(), second.is_ok()].iter().filter(|done| **done).count(), 1);
    let error = first.and(second).expect_err("one of them is refused").to_string();
    assert!(!error.contains("invoice_items"), "a person can read it: {error}");
    Ok(())
}

/// The unique index holds when both writers forget the lock.
#[laravel::test]
async fn the_database_reserves_an_instalment_once(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.fixed(&[("2027-03-20", 600_000)]).await?;
    let source = (s.case.id, s.open().await?[0]);
    let first = other_draft(&s, s.client.id).await?;
    let second = other_draft(&s, s.client.id).await?;
    let (one, other) = tokio::join!(insert(first, source, 600_000), insert(second, source, 600_000));
    assert_eq!([one.is_ok(), other.is_ok()].iter().filter(|done| **done).count(), 1);
    let error = one.and(other).expect_err("one of them is refused").to_string();
    assert!(error.contains("invoice_items_reserved_fee_instalment"), "{error}");
    Ok(())
}

#[laravel::test]
async fn a_fee_item_needs_the_client_and_the_amount_of_the_fee(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.fixed(&[("2027-03-20", 600_000)]).await?;
    let source = (s.case.id, s.open().await?[0]);
    let other = create!(Contact::factory() { firm_id: s.firm.id, contact_type: "client", name: "Outra" }).await?;
    let own = other_draft(&s, s.client.id).await?;
    let of_other = other_draft(&s, other.id).await?;
    for (draft, amount) in [(of_other, 600_000), (own, 599_999)] {
        let error = insert(draft, source, amount).await.expect_err("refused").to_string();
        assert!(error.contains("must reserve an agreed fee"), "{error}");
    }
    insert(own, source, 600_000).await
}

#[laravel::test]
async fn a_planned_instalment_only_leaves_the_plan_and_never_from_an_invoice(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.fixed(&[("2027-03-20", 600_000), ("2027-08-20", 400_000)]).await?;
    let open = s.open().await?;
    s.draft(&[&format!("parcela:{}", open[0])]).await?;
    let (held, free) = (open[0], open[1]);
    let amount = query!("UPDATE case_fee_instalments SET amount_cents=1 WHERE id={free}")
        .update()
        .await;
    assert!(amount.is_err(), "the amount is what was agreed");
    let deleted = query!("DELETE FROM case_fee_instalments WHERE id={free}")
        .delete()
        .await;
    assert!(deleted.is_err());
    let error = query!("UPDATE case_fee_instalments SET removed_at=now() WHERE id={held}")
        .update()
        .await;
    assert!(error.expect_err("refused").to_string().contains("on an invoice"));
    query!("UPDATE case_fee_instalments SET removed_at=now() WHERE id={free}")
        .update()
        .await?;
    let back = query!("UPDATE case_fee_instalments SET removed_at=NULL WHERE id={free}")
        .update()
        .await;
    assert!(back.is_err());
    Ok(())
}
