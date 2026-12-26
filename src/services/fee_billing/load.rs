use std::collections::BTreeMap;

use laravel::db::{self, Transaction};
use laravel::time::civil::Date;

use super::book::FeeBook;
use super::claims::{ChargedBy, Claim, EventTarget, SourceView};
use super::instalments::Instalment;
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
    load_cases_tx(tx, (firm_id, case_id), &mut books).await?;
    load_reopenings_tx(tx, (firm_id, case_id), &mut books).await?;
    load_plans_tx(tx, (firm_id, case_id), &mut books).await?;
    load_pauses_tx(tx, (firm_id, case_id), &mut books).await?;
    load_charged_before_tx(tx, (firm_id, case_id), &mut books).await?;
    load_instalments_tx(tx, (firm_id, case_id), &mut books).await?;
    load_billed_tx(tx, (firm_id, case_id), &mut books).await?;
    load_events_tx(tx, (firm_id, case_id), &mut books).await?;
    load_statements_tx(tx, (firm_id, case_id), &mut books).await?;
    Ok(books)
}

type Scope = (i64, Option<i64>);

type TermsRow = (i64, i32, String, i64, Date, Option<bool>, Option<String>, Option<i64>);

async fn load_terms_tx(tx: &mut Transaction<'_>, (firm_id, case_id): Scope, books: &mut Books) -> laravel::Result<()> {
    let rows = tx
        .query(
            "SELECT legal_case_id,version,fee_kind,COALESCE(amount_cents,0),effective_on,adds_to_previous,
               array_to_string(replaced_versions,','),client_contact_id
             FROM case_fee_agreements
             WHERE firm_id=$1 AND ($2::bigint IS NULL OR legal_case_id=$2) AND fee_kind<>'exito'
             ORDER BY legal_case_id,version",
        )
        .bind(firm_id)
        .bind(case_id)
        .select_as::<TermsRow>()
        .await?;
    for (case, version, fee_kind, amount_cents, effective_on, adds, replaced, client_id) in rows {
        books.entry(case).or_default().terms.push(Terms {
            version,
            fee_kind,
            amount_cents,
            effective_on,
            adds,
            replaced: replaced.as_deref().map(read_versions),
            client_id,
        });
    }
    Ok(())
}

/// A list of versions as `array_to_string` gives it.
pub(crate) fn read_versions(list: &str) -> Vec<i32> {
    list.split(',').filter_map(|version| version.parse().ok()).collect()
}

/// The client of each case, and whether it ended, with the day when somebody wrote it down.
async fn load_cases_tx(tx: &mut Transaction<'_>, (firm_id, case_id): Scope, books: &mut Books) -> laravel::Result<()> {
    let rows = tx
        .query(
            "SELECT id,contact_id,status IN ('closed','archived'),closed_on FROM legal_cases
             WHERE firm_id=$1 AND ($2::bigint IS NULL OR id=$2)
               AND EXISTS(SELECT 1 FROM case_fee_agreements a WHERE a.firm_id=legal_cases.firm_id AND a.legal_case_id=legal_cases.id)",
        )
        .bind(firm_id)
        .bind(case_id)
        .select_as::<(i64, Option<i64>, bool, Option<Date>)>()
        .await?;
    for (case, client_id, closed, closed_on) in rows {
        let book = books.entry(case).or_default();
        book.client_id = client_id;
        book.closed = closed;
        book.closed_in = closed_on.filter(|_| closed).map(Month::of);
    }
    Ok(())
}

async fn load_reopenings_tx(
    tx: &mut Transaction<'_>,
    (firm_id, case_id): Scope,
    books: &mut Books,
) -> laravel::Result<()> {
    let rows = tx
        .query(
            "SELECT legal_case_id,closed_on,reopened_on FROM legal_case_reopenings
             WHERE firm_id=$1 AND ($2::bigint IS NULL OR legal_case_id=$2) ORDER BY id",
        )
        .bind(firm_id)
        .bind(case_id)
        .select_as::<(i64, Option<Date>, Date)>()
        .await?;
    for (case, closed_on, reopened_on) in rows {
        if let Some(book) = books.get_mut(&case) {
            book.reopened.push((closed_on.map(Month::of), Month::of(reopened_on)));
        }
    }
    Ok(())
}

async fn load_plans_tx(tx: &mut Transaction<'_>, (firm_id, case_id): Scope, books: &mut Books) -> laravel::Result<()> {
    let plans = tx
        .query(
            "SELECT legal_case_id,revision,saved_on,agreement_version,first_month,last_month FROM case_fee_plans
             WHERE firm_id=$1 AND ($2::bigint IS NULL OR legal_case_id=$2)",
        )
        .bind(firm_id)
        .bind(case_id)
        .select_as::<(i64, i32, Date, i32, Option<Date>, Option<Date>)>()
        .await?;
    for (case, revision, saved_on, version, first, last) in plans {
        let book = books.entry(case).or_default();
        book.revision = revision;
        book.planned_on = Some(saved_on);
        book.planned_version = version;
        book.first_month = first.map(Month::of);
        book.last_month = last.map(Month::of);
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

async fn load_charged_before_tx(
    tx: &mut Transaction<'_>,
    (firm_id, case_id): Scope,
    books: &mut Books,
) -> laravel::Result<()> {
    let rows = tx
        .query(
            "SELECT legal_case_id,agreement_version,amount_cents FROM case_fee_charged_before
             WHERE firm_id=$1 AND ($2::bigint IS NULL OR legal_case_id=$2)",
        )
        .bind(firm_id)
        .bind(case_id)
        .select_as::<(i64, i32, i64)>()
        .await?;
    for (case, version, cents) in rows {
        books.entry(case).or_default().charged_before.insert(version, cents);
    }
    Ok(())
}

type InstalmentRow = (i64, i64, i32, Option<i64>, i32, i32, Date, i64, bool);

async fn load_instalments_tx(
    tx: &mut Transaction<'_>,
    (firm_id, case_id): Scope,
    books: &mut Books,
) -> laravel::Result<()> {
    let instalments = tx
        .query(
            "SELECT legal_case_id,id,agreement_version,client_contact_id,number,total,due_on,amount_cents,given_up
             FROM case_fee_instalments
             WHERE firm_id=$1 AND ($2::bigint IS NULL OR legal_case_id=$2) AND (removed_at IS NULL OR given_up)
             ORDER BY due_on,id",
        )
        .bind(firm_id)
        .bind(case_id)
        .select_as::<InstalmentRow>()
        .await?;
    for (case, id, version, client_id, number, total, due_on, amount_cents, given_up) in instalments {
        let book = books.entry(case).or_default();
        let list = if given_up {
            &mut book.given_up
        } else {
            &mut book.instalments
        };
        list.push(Instalment {
            id,
            version,
            client_id,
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
            "SELECT fee_case_id,fee_month,fee_instalment_id,amount_cents FROM invoice_items
             WHERE firm_id=$1 AND ($2::bigint IS NULL OR fee_case_id=$2) AND kind='honorario' AND reservation_active",
        )
        .bind(firm_id)
        .bind(case_id)
        .select_as::<(i64, Option<Date>, Option<i64>, i64)>()
        .await?;
    for (case, month, instalment, cents) in rows {
        let book = books.entry(case).or_default();
        book.billed_months.extend(month.map(|day| (Month::of(day), cents)));
        book.billed_instalments.extend(instalment.map(|id| (id, cents)));
    }
    Ok(())
}

type ClaimRow = (i64, Date, i64, Option<String>, Option<Date>, Option<i64>);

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
        .select_as::<ClaimRow>()
        .await?;
    add_claims(books, ChargedBy::Event, rows);
    Ok(())
}

/// Fees kept from the client's money without a title. The month or instalment that a person named says of which case
/// they are. Without an answer it is the case that the agreement or the authorization is for, or else the case of the
/// receipts and every case with a fee that this client agreed.
async fn load_statements_tx(
    tx: &mut Transaction<'_>,
    (firm_id, case_id): Scope,
    books: &mut Books,
) -> laravel::Result<()> {
    let rows = tx
        .query(
            "SELECT a.legal_case_id,s.transferred_on,s.fees_cents,f.fee_target,f.fee_month,part.id
             FROM client_fund_statements s
             JOIN LATERAL (SELECT max(i.legal_case_id) AS legal_case_id,
                 CASE WHEN max(i.case_fee_agreement_id) IS NULL THEN max(basis.legal_case_id)
                      ELSE max(i.legal_case_id) END AS only_case_id
               FROM client_fund_statement_items i
               LEFT JOIN fee_retention_authorizations basis ON basis.firm_id=i.firm_id AND basis.id=i.authorization_id
               WHERE i.firm_id=s.firm_id AND i.statement_id=s.id AND i.fee_entry_id IS NOT NULL
               HAVING count(*)>0) own ON true
             LEFT JOIN client_fund_statement_fees f ON f.firm_id=s.firm_id AND f.statement_id=s.id
             LEFT JOIN case_fee_instalments part
               ON part.firm_id=f.firm_id AND part.id=f.fee_instalment_id AND part.removed_at IS NULL
             JOIN LATERAL (SELECT DISTINCT a.legal_case_id FROM case_fee_agreements a
               JOIN legal_cases lc ON lc.firm_id=a.firm_id AND lc.id=a.legal_case_id
               WHERE a.firm_id=s.firm_id AND a.fee_kind<>'exito' AND CASE
                 WHEN f.statement_id IS NOT NULL THEN a.legal_case_id=f.legal_case_id
                 WHEN own.only_case_id IS NOT NULL THEN a.legal_case_id=own.only_case_id
                 ELSE a.legal_case_id=own.legal_case_id OR COALESCE(a.client_contact_id,lc.contact_id)=s.contact_id
                   OR EXISTS(SELECT 1 FROM case_fee_instalments owed WHERE owed.firm_id=a.firm_id AND owed.legal_case_id=a.legal_case_id
                             AND owed.removed_at IS NULL AND owed.client_contact_id=s.contact_id) END) a ON true
             WHERE s.firm_id=$1 AND ($2::bigint IS NULL OR a.legal_case_id=$2) AND s.fees_cents>0
               AND NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals r
                              WHERE r.firm_id=s.firm_id AND r.statement_id=s.id)
             ORDER BY s.transferred_on,s.id",
        )
        .bind(firm_id)
        .bind(case_id)
        .select_as::<ClaimRow>()
        .await?;
    add_claims(books, ChargedBy::Statement, rows);
    Ok(())
}

fn add_claims(books: &mut Books, by: ChargedBy, rows: Vec<ClaimRow>) {
    for (case, on, amount_cents, kind, month, instalment) in rows {
        books.entry(case).or_default().claims.push(Claim {
            by,
            on,
            amount_cents,
            target: EventTarget::stored(kind.as_deref(), month, instalment),
        });
    }
}

/// Says of whom a month or an instalment is, when that is not the client of the case now.
pub async fn name_other_clients(firm_id: i64, views: Vec<&mut SourceView>) -> laravel::Result<()> {
    let ids = views.iter().filter_map(|view| view.other_client).collect();
    let names = contact_names(firm_id, ids).await?;
    for view in views {
        let name = view.other_client.and_then(|id| names.get(&id));
        view.description.extend(name.map(|name| format!(", de {name}")));
    }
    Ok(())
}

pub async fn contact_names(firm_id: i64, ids: Vec<i64>) -> laravel::Result<BTreeMap<i64, String>> {
    if ids.is_empty() {
        return Ok(BTreeMap::new());
    }
    let names = db::query!("SELECT id,name FROM contacts WHERE firm_id={firm_id} AND id IN ({...ids})")
        .select_as::<(i64, String)>()
        .await?;
    Ok(names.into_iter().collect())
}
