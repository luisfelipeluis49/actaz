use std::time::Duration;

use super::{assert_closed, emit, estimate_digest, june, june_draft, office, status_of};
use app::services::{month_closing, taxes};
use laravel::db::{self, query};
use laravel::testing::prelude::*;
use laravel::time::civil::Date;

#[laravel::test]
async fn closing_keeps_the_figures_that_the_person_saw(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let draft = june_draft(&office).await?;
    emit(&office, draft, "2027-06-10").await?;
    let bill = office.title("pagar", 100_000, "2027-06-01").await?;
    office.pay(bill, 100_000, 5_000, "2027-06-20").await?;
    let review = month_closing::review(office.firm.id, june()).await?;
    assert_eq!(
        (
            review.result.income_cents.as_str(),
            review.result.expense_cents.as_str()
        ),
        ("1000000", "105000"),
        "with the late fee"
    );
    office.close_june().await?;

    let live = taxes::compute(office.firm.id, june()).await?;
    assert_eq!(estimate_digest(&office).await?, (live.digest(), true));
    let confirmed = taxes::confirmations(office.firm.id, june()).await?;
    assert_eq!(confirmed.len(), 1);
    assert_eq!(confirmed[0].computed_sha256, live.digest());

    // A setting that changes the calculation does not touch what was closed.
    query!("UPDATE firms SET iss_rate_bps=200 WHERE id={office.firm.id}")
        .update()
        .await?;
    let (csv, _) = taxes::month_csv(office.firm.id, june()).await?;
    let changed = taxes::compute(office.firm.id, june()).await?;
    assert_ne!(changed.digest(), live.digest());
    assert_eq!(estimate_digest(&office).await?, (live.digest(), true));
    assert!(csv.contains("conferido #1") && !csv.contains("alterado"), "{csv}");
    let revision = taxes::profile(office.firm.id).await?.revision;
    let again = taxes::confirm(office.firm.id, office.admin.id, june(), revision, &changed.digest()).await;
    assert_eq!(status_of(again), 409, "nothing new to confirm in a closed month");
    Ok(())
}

/// The basis of the firm decides the result of a month, and a firm may change it later.
#[laravel::test]
async fn a_closed_month_keeps_its_result_when_the_firm_changes_the_basis(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let firm = office.firm.id;
    office.title("receber", 80_000, "2027-06-01").await?;
    office.close_june().await?;
    query!("UPDATE firms SET revenue_recognition='caixa' WHERE id={firm}")
        .update()
        .await?;
    assert_eq!(office.books("2027-06").await?.0, "0", "nothing was received in June");
    let shown = month_closing::review(firm, june()).await?;
    let result = shown.result;
    assert_eq!(
        (
            result.recognition.as_str(),
            result.income_cents.as_str(),
            result.result_cents.as_str()
        ),
        ("competencia", "80000", "80000")
    );
    query!("UPDATE firms SET tax_regime='carne_leao',legal_form='autonomo_pf' WHERE id={firm}")
        .update()
        .await?;
    assert_eq!(month_closing::review(firm, june()).await?.digest, shown.digest);
    Ok(())
}

/// A snapshot with the same values is used again, so the history has no copies.
#[laravel::test]
async fn closing_uses_a_confirmation_with_the_same_values(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let live = taxes::compute(office.firm.id, june()).await?;
    let revision = taxes::profile(office.firm.id).await?.revision;
    taxes::confirm(office.firm.id, office.admin.id, june(), revision, &live.digest()).await?;
    office.close_june().await?;
    assert_eq!(taxes::confirmations(office.firm.id, june()).await?.len(), 1);
    Ok(())
}

#[laravel::test]
async fn only_an_ended_month_with_the_figures_of_now_can_be_closed(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let (firm_id, admin) = (office.firm.id, office.admin.id);
    let seen = month_closing::review(firm_id, june()).await?.digest;
    office.rent(1_000, "2027-06-10", "2027-06-01").await?;
    assert_eq!(
        status_of(month_closing::close(firm_id, admin, june(), &seen).await),
        422
    );
    let october = Date::new(2027, 10, 1)?;
    let current = month_closing::review(firm_id, october).await?.digest;
    assert_eq!(
        status_of(month_closing::close(firm_id, admin, october, &current).await),
        422
    );
    office.close_june().await?;
    let now = month_closing::review(firm_id, june()).await?.digest;
    assert_eq!(
        status_of(month_closing::close(firm_id, admin, june(), &now).await),
        422,
        "closed already"
    );
    Ok(())
}

/// A month without an estimate, of a firm in the Simples with IBS and CBS outside the DAS, keeps the reason.
#[laravel::test]
async fn a_month_that_is_not_calculated_can_be_closed(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let id = office.firm.id;
    query!("UPDATE firms SET iss_rate_bps=NULL WHERE id={id}")
        .update()
        .await?;
    let reason = taxes::compute(id, june()).await?.not_calculated;
    assert_eq!(reason.as_deref(), Some("sem_aliquota_iss"));
    office.close_june().await?;
    query!("UPDATE firms SET iss_rate_bps=500 WHERE id={id}")
        .update()
        .await?;
    let shown = taxes::estimate(id, june()).await?;
    assert_eq!((shown.stored, shown.computation.not_calculated), (true, reason));
    assert!(
        taxes::confirmations(id, june()).await?.is_empty(),
        "there are no amounts to confirm"
    );
    Ok(())
}

/// The figures that a write has just changed are not closed. The tests share one transaction, so this says nothing about
/// the locks (`FOR UPDATE` in the closing, `FOR KEY SHARE` in `finance_month_is_closed`).
#[laravel::test]
async fn a_write_at_the_same_time_is_in_the_closing_or_refused(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let firm_id = office.firm.id;
    let rent = crate::common::finance::category(firm_id, "aluguel").await?;
    let text = laravel::crypt::encrypt_string("Aluguel")?;
    let seen = month_closing::review(firm_id, june()).await?.digest;
    let (begin, begun) = tokio::sync::oneshot::channel();
    let begin = std::sync::Mutex::new(Some(begin));
    let write = Box::pin(db::transaction(async |tx| {
        tx.query("INSERT INTO finance_entries(firm_id,account_id,category_id,amount_cents,direction,occurred_on,competence_month,description,created_by)
            VALUES($1,$2,$3,700,'saida','2027-06-10','2027-06-01',$4,$5)")
            .bind(firm_id).bind(office.bank).bind(rent).bind(&text).bind(office.member)
            .insert().await?;
        begin.lock().expect("lock").take().map(|sender| sender.send(()));
        tokio::time::sleep(Duration::from_millis(300)).await;
        Ok(())
    }));
    let close = Box::pin(async {
        begun.await.expect("the write has begun");
        month_closing::close(firm_id, office.admin.id, june(), &seen).await
    });
    let (written, closed) = tokio::join!(write, close);
    written?;
    assert_eq!(status_of(closed), 422, "the figures changed");
    assert_eq!(office.books("2027-06").await?.1, "700");
    office.close_june().await?;
    let later = office.rent(1, "2027-06-10", "2027-06-01").await;
    assert_closed("a write after the closing", "occurred_on", later);
    Ok(())
}
