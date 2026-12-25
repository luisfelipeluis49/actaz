use std::time::Duration;

use super::records::case_of_a_client;
use super::{Office, assert_closed, emit, estimate_digest, june, june_draft, office, status_of};
use app::services::{finance_books, month_closing, taxes};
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

/// Carnê-Leão has no estimate of the firm's taxes. A regime chosen later does not give the closed month one.
#[laravel::test]
async fn a_month_closed_without_an_estimate_stays_without_one(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let firm = office.firm.id;
    query!(
        "UPDATE firms SET tax_regime='carne_leao',legal_form='autonomo_pf',revenue_recognition='caixa' WHERE id={firm}"
    )
    .update()
    .await?;
    office.close_june().await?;
    query!("UPDATE firms SET tax_regime='lucro_presumido',legal_form='sociedade' WHERE id={firm}")
        .update()
        .await?;
    let shown = taxes::estimate(firm, june()).await?;
    assert!(shown.stored && shown.computation.is_none(), "no new calculation");
    assert!(month_closing::review(firm, june()).await?.estimate.is_none());
    let (csv, rows) = taxes::month_csv(firm, june()).await?;
    assert_eq!(rows, 1);
    let row = csv.lines().nth(1).expect("the row");
    assert!(
        row.contains("sem estimativa") && row.contains("fechado sem estimativa"),
        "{row}"
    );
    assert_eq!(
        row.matches(',').count(),
        csv.lines().next().unwrap().matches(',').count()
    );
    let page = app
        .get("/erp/adm/impostos?month=2027-06")
        .acting_as(&office.admin)
        .await;
    let page = page.assert_ok().assert_inertia();
    assert!(page.prop("computation").unwrap().is_null());
    assert_eq!(page.prop("stored_estimate").unwrap(), true);
    // An open month of the same firm has its estimate.
    let july = Date::new(2027, 7, 1)?;
    assert!(taxes::estimate(firm, july).await?.computation.is_some());
    Ok(())
}

/// A self-employed lawyer with a person as client, who paid in June and in July. Returns the client.
async fn autonomo_with_a_payer(office: &Office) -> laravel::Result<i64> {
    let firm = office.firm.id;
    query!(
        "UPDATE firms SET tax_regime='carne_leao',legal_form='autonomo_pf',revenue_recognition='caixa' WHERE id={firm}"
    )
    .update()
    .await?;
    let payer = case_of_a_client(office).await?.1;
    let document = laravel::crypt::encrypt_string("52998224725")?;
    query!("UPDATE contacts SET is_company=false,tax_document_encrypted={document} WHERE id={payer}")
        .update()
        .await?;
    for (cents, month) in [(80_000, "2027-06"), (30_000, "2027-07")] {
        office.fees_from(payer, cents, month).await?;
    }
    office.rent(5_000, "2027-06-15", "2027-06-01").await?;
    Ok(payer)
}

/// Whether a payer counts as PF or PJ follows the contact, which may be corrected after the closing.
#[laravel::test]
async fn a_closed_month_keeps_who_paid_an_autonomo(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let (firm, admin) = (office.firm.id, office.admin.id);
    let payer = autonomo_with_a_payer(&office).await?;
    let seen = month_closing::review(firm, june()).await?;
    let june_split = [("2027-06", "PF", "80000"), ("2027-06", "—", "5000")];
    assert_eq!(split(&seen.payer_split), june_split);
    let is_company = async |yes: bool| {
        let row = query!("UPDATE contacts SET is_company={yes} WHERE id={payer}");
        row.update().await
    };
    is_company(true).await?;
    let changed = month_closing::close(firm, admin, june(), &seen.digest).await;
    assert_eq!(status_of(changed), 422, "the person saw another split");
    is_company(false).await?;
    office.close_june().await?;

    is_company(true).await?;
    let shown = month_closing::review(firm, june()).await?;
    assert_eq!(split(&shown.payer_split), june_split);
    assert_eq!(shown.digest, seen.digest);
    let books = finance_books::books_report(firm, admin, "2027-06", "2027-07").await?;
    let july = ("2027-07", "PJ", "30000");
    assert_eq!(split(&books.autonomo), [june_split[0], june_split[1], july]);
    let year = [("2027", "PF", "80000"), ("2027", "PJ", "30000"), ("2027", "—", "5000")];
    assert_eq!(split(&books.autonomo_year_summary), year);
    Ok(())
}

/// The order inside a month follows the locale of the database.
fn split(rows: &[finance_books::AutonomoRow]) -> Vec<(&str, &str, &str)> {
    let rows = rows.iter();
    let mut rows: Vec<_> = rows
        .map(|row| (row.month.as_str(), row.payer_type.as_str(), row.total_cents.as_str()))
        .collect();
    rows.sort_unstable();
    rows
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
    let stored = shown.computation.expect("the reason is stored");
    assert_eq!((shown.stored, stored.not_calculated), (true, reason));
    assert!(
        taxes::confirmations(id, june()).await?.is_empty(),
        "there are no amounts to confirm"
    );
    Ok(())
}

/// The figures that a write has just changed are not closed. The tests share one transaction, so the locks have their own
/// test in `locks.rs`.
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
