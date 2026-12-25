use std::collections::BTreeMap;

use laravel::db::{self, Transaction};
use laravel::time::civil::Date;

use super::book::{FeeBook, Instalment};
use super::claims::{EventClaim, EventTarget};
use super::month::Month;
use super::terms::Terms;

type Books = BTreeMap<i64, FeeBook>;

/// The books of every case of the firm that has a fee agreement, by case.
pub async fn books(firm_id: i64) -> laravel::Result<Books> {
    db::transaction(async |tx| load_tx(tx, firm_id, None).await).await
}

/// The book of one case; empty when it has no fee agreement.
pub async fn book(firm_id: i64, case_id: i64) -> laravel::Result<FeeBook> {
    db::transaction(async |tx| book_tx(tx, firm_id, case_id).await).await
}

/// What is charged at the same time shows only after the firm's lock, so a caller that writes takes it first.
pub(crate) async fn book_tx(tx: &mut Transaction<'_>, firm_id: i64, case_id: i64) -> laravel::Result<FeeBook> {
    let mut books = load_tx(tx, firm_id, Some(case_id)).await?;
    Ok(books.remove(&case_id).unwrap_or_default())
}

/// The case of an instalment that is still planned.
pub(crate) async fn instalment_case_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    instalment_id: i64,
) -> laravel::Result<i64> {
    tx.query("SELECT legal_case_id FROM case_fee_instalments WHERE firm_id=$1 AND id=$2 AND removed_at IS NULL")
        .bind(firm_id)
        .bind(instalment_id)
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

async fn load_tx(tx: &mut Transaction<'_>, firm_id: i64, case_id: Option<i64>) -> laravel::Result<Books> {
    let mut books = Books::new();
    load_terms_tx(tx, (firm_id, case_id), &mut books).await?;
    load_closings_tx(tx, (firm_id, case_id), &mut books).await?;
    load_plans_tx(tx, (firm_id, case_id), &mut books).await?;
    load_pauses_tx(tx, (firm_id, case_id), &mut books).await?;
    load_instalments_tx(tx, (firm_id, case_id), &mut books).await?;
    load_billed_tx(tx, (firm_id, case_id), &mut books).await?;
    load_events_tx(tx, (firm_id, case_id), &mut books).await?;
    Ok(books)
}

type Scope = (i64, Option<i64>);

async fn load_terms_tx(tx: &mut Transaction<'_>, (firm_id, case_id): Scope, books: &mut Books) -> laravel::Result<()> {
    let rows = tx
        .query(
            "SELECT legal_case_id,version,fee_kind,COALESCE(amount_cents,0),effective_on,adds_to_previous,client_contact_id
             FROM case_fee_agreements
             WHERE firm_id=$1 AND ($2::bigint IS NULL OR legal_case_id=$2) AND fee_kind<>'exito'
             ORDER BY legal_case_id,version",
        )
        .bind(firm_id)
        .bind(case_id)
        .select_as::<(i64, i32, String, i64, Date, Option<bool>, Option<i64>)>()
        .await?;
    for (case, version, fee_kind, amount_cents, effective_on, adds, client_id) in rows {
        books.entry(case).or_default().terms.push(Terms {
            version,
            fee_kind,
            amount_cents,
            effective_on,
            adds,
            client_id,
        });
    }
    Ok(())
}

/// Cases that ended, with the day when somebody wrote it down.
async fn load_closings_tx(
    tx: &mut Transaction<'_>,
    (firm_id, case_id): Scope,
    books: &mut Books,
) -> laravel::Result<()> {
    let rows = tx
        .query(
            "SELECT id,closed_on FROM legal_cases
             WHERE firm_id=$1 AND ($2::bigint IS NULL OR id=$2) AND status IN ('closed','archived')
               AND EXISTS(SELECT 1 FROM case_fee_agreements a WHERE a.firm_id=legal_cases.firm_id AND a.legal_case_id=legal_cases.id)",
        )
        .bind(firm_id)
        .bind(case_id)
        .select_as::<(i64, Option<Date>)>()
        .await?;
    for (case, closed_on) in rows {
        let book = books.entry(case).or_default();
        book.closed = true;
        book.closed_in = closed_on.map(Month::of);
    }
    Ok(())
}

async fn load_plans_tx(tx: &mut Transaction<'_>, (firm_id, case_id): Scope, books: &mut Books) -> laravel::Result<()> {
    let plans = tx
        .query(
            "SELECT legal_case_id,revision,first_month,last_month,charged_before_cents FROM case_fee_plans
             WHERE firm_id=$1 AND ($2::bigint IS NULL OR legal_case_id=$2)",
        )
        .bind(firm_id)
        .bind(case_id)
        .select_as::<(i64, i32, Option<Date>, Option<Date>, i64)>()
        .await?;
    for (case, revision, first, last, charged_before) in plans {
        let book = books.entry(case).or_default();
        book.revision = revision;
        book.first_month = first.map(Month::of);
        book.last_month = last.map(Month::of);
        book.charged_before_cents = charged_before;
    }
    Ok(())
}

async fn load_pauses_tx(tx: &mut Transaction<'_>, (firm_id, case_id): Scope, books: &mut Books) -> laravel::Result<()> {
    let pauses = tx
        .query(
            "SELECT legal_case_id,from_month,to_month FROM case_fee_pauses
             WHERE firm_id=$1 AND ($2::bigint IS NULL OR legal_case_id=$2) ORDER BY from_month,id",
        )
        .bind(firm_id)
        .bind(case_id)
        .select_as::<(i64, Date, Option<Date>)>()
        .await?;
    for (case, from, to) in pauses {
        let pause = (Month::of(from), to.map(Month::of));
        books.entry(case).or_default().pauses.push(pause);
    }
    Ok(())
}

async fn load_instalments_tx(
    tx: &mut Transaction<'_>,
    (firm_id, case_id): Scope,
    books: &mut Books,
) -> laravel::Result<()> {
    let instalments = tx
        .query(
            "SELECT legal_case_id,id,number,total,due_on,amount_cents FROM case_fee_instalments
             WHERE firm_id=$1 AND ($2::bigint IS NULL OR legal_case_id=$2) AND removed_at IS NULL ORDER BY due_on,id",
        )
        .bind(firm_id)
        .bind(case_id)
        .select_as::<(i64, i64, i32, i32, Date, i64)>()
        .await?;
    for (case, id, number, total, due_on, amount_cents) in instalments {
        books.entry(case).or_default().instalments.push(Instalment {
            id,
            number,
            total,
            due_on,
            amount_cents,
        });
    }
    Ok(())
}

/// Months and instalments on a draft or an issued invoice. A cancelled invoice gives them back.
async fn load_billed_tx(tx: &mut Transaction<'_>, (firm_id, case_id): Scope, books: &mut Books) -> laravel::Result<()> {
    let rows = tx
        .query(
            "SELECT fee_case_id,fee_month,fee_instalment_id FROM invoice_items
             WHERE firm_id=$1 AND ($2::bigint IS NULL OR fee_case_id=$2) AND kind='honorario' AND reservation_active",
        )
        .bind(firm_id)
        .bind(case_id)
        .select_as::<(i64, Option<Date>, Option<i64>)>()
        .await?;
    for (case, month, instalment) in rows {
        let book = books.entry(case).or_default();
        book.billed_months.extend(month.map(Month::of));
        book.billed_instalments.extend(instalment);
    }
    Ok(())
}

type EventRow = (i64, Date, i64, Option<String>, Option<Date>, Option<i64>);

/// Contractual fee events that have a receivable of their own. One whose instalment left the plan says nothing any more.
async fn load_events_tx(tx: &mut Transaction<'_>, (firm_id, case_id): Scope, books: &mut Books) -> laravel::Result<()> {
    let rows = tx
        .query(
            "SELECT e.legal_case_id,e.recognition_on,e.amount_cents,e.fee_target,e.fee_month,part.id
             FROM case_fee_events e
             LEFT JOIN case_fee_instalments part
               ON part.firm_id=e.firm_id AND part.id=e.fee_instalment_id AND part.removed_at IS NULL
             WHERE e.firm_id=$1 AND ($2::bigint IS NULL OR e.legal_case_id=$2) AND e.event_kind='contratual'
               AND e.stage IN ('a_receber','receita_realizada') ORDER BY e.recognition_on,e.id",
        )
        .bind(firm_id)
        .bind(case_id)
        .select_as::<EventRow>()
        .await?;
    for (case, recognised_on, amount_cents, kind, month, instalment) in rows {
        books.entry(case).or_default().events.push(EventClaim {
            recognised_on,
            amount_cents,
            target: EventTarget::stored(kind.as_deref(), month, instalment),
        });
    }
    Ok(())
}
