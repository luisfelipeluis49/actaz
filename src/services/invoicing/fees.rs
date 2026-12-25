//! Agreed fees in the queue and on a draft (#519, ADR 0099). `fee_billing` says what is due.
use std::collections::BTreeMap;

use laravel::crypt;
use laravel::db::{self, Transaction};
use laravel::time::civil::Date;
use serde::Serialize;
use serde_json::json;

use super::{BlockedRow, audit_tx, field_error};
use crate::services::fee_billing::{self, Due, FeeBook, Month, Source};

/// What a person picks in the queue: one month of a case, or one instalment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum FeeKey {
    Month { case_id: i64, month: Month },
    Instalment(i64),
}

impl FeeKey {
    fn new(case_id: i64, source: Source) -> Self {
        match source {
            Source::Month(month) => Self::Month { case_id, month },
            Source::Instalment(id) => Self::Instalment(id),
        }
    }

    /// `mensal:<case>:<yyyy-mm>` or `parcela:<id>`.
    pub fn code(self) -> String {
        match self {
            Self::Month { case_id, month } => format!("mensal:{case_id}:{}", month.code()),
            Self::Instalment(id) => format!("parcela:{id}"),
        }
    }

    pub fn parse(code: &str) -> Option<Self> {
        let (kind, rest) = code.split_once(':')?;
        match kind {
            "mensal" => {
                let (case_id, month) = rest.split_once(':')?;
                let (case_id, month) = (case_id.parse().ok()?, Month::parse(month)?);
                Some(Self::Month { case_id, month })
            }
            "parcela" => rest.parse().ok().map(Self::Instalment),
            _ => None,
        }
    }

    fn source(self) -> Source {
        match self {
            Self::Month { month, .. } => Source::Month(month),
            Self::Instalment(id) => Source::Instalment(id),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct FeeQueueRow {
    /// See [`FeeKey::code`].
    pub fee: String,
    pub client_id: i64,
    pub client_name: String,
    #[serde(skip)]
    pub legal_case_id: i64,
    pub case_label: String,
    pub description: String,
    pub due_on: Option<String>,
    pub amount_cents: String,
    /// Why a person must look before ticking it.
    pub notes: Vec<String>,
}

/// What agreed fees have to bill now, and what stops the others.
#[derive(Debug, Default)]
pub struct AgreedFees {
    pub due: Vec<FeeQueueRow>,
    pub blocked: Vec<BlockedRow>,
    books: BTreeMap<i64, FeeBook>,
}

impl AgreedFees {
    /// The fee of the case on this day may already pay for the hours worked on it.
    pub fn covers(&self, case_id: i64, worked_on: Date) -> bool {
        self.books
            .get(&case_id)
            .is_some_and(|book| book.covers_hours(worked_on))
    }
}

#[derive(db::FromRow)]
struct CaseRow {
    id: i64,
    label: String,
    client_id: Option<i64>,
}

#[derive(Clone, db::FromRow)]
struct Client {
    id: i64,
    name: String,
    contact_type: String,
}

fn blocked(
    case: &CaseRow,
    client: Option<&Client>,
    missing: &str,
    (done_on, amount_cents): (String, i64),
) -> BlockedRow {
    BlockedRow {
        kind: "honorario".to_owned(),
        id: case.id,
        legal_case_id: case.id,
        case_label: case.label.clone(),
        client_id: client.map(|client| client.id),
        client_name: client.map(|client| client.name.clone()),
        missing: missing.to_owned(),
        done_on,
        minutes: None,
        amount_cents: amount_cents.to_string(),
    }
}

pub async fn agreed_fees(firm_id: i64) -> laravel::Result<AgreedFees> {
    let books = fee_billing::books(firm_id).await?;
    let cases = cases_with_fees(firm_id).await?;
    let clients = clients_of(firm_id, &books, &cases).await?;
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date();
    let mut fees = AgreedFees::default();
    for case in &cases {
        let Some(book) = books.get(&case.id) else { continue };
        let own = case.client_id.and_then(|id| clients.get(&id));
        for (missing, cents) in book.missing(today) {
            fees.blocked
                .push(blocked(case, own, missing, (today.to_string(), cents)));
        }
        for due in book.due(today) {
            place(&mut fees, case, (due, &clients), &today.to_string());
        }
    }
    fees.books = books;
    Ok(fees)
}

/// Into the queue of whoever agreed the fee, or into what waits for a client.
fn place(fees: &mut AgreedFees, case: &CaseRow, (due, clients): (Due, &BTreeMap<i64, Client>), today: &str) {
    let due_on = due.due_on.map(|day| day.to_string());
    let client = due.client_id.or(case.client_id).and_then(|id| clients.get(&id));
    let missing = match client.map(|client| client.contact_type.as_str()) {
        Some("client") => None,
        Some(_) => Some("contato_lead"),
        None => Some("sem_contato"),
    };
    let (Some(client), None) = (client, missing) else {
        let day = due_on.unwrap_or_else(|| today.to_owned());
        let missing = missing.unwrap_or("sem_contato");
        return fees
            .blocked
            .push(blocked(case, client, missing, (day, due.amount_cents)));
    };
    let mut notes = due.notes;
    if case.client_id != Some(client.id) {
        notes.push("Quem combinou este valor não é mais o cliente do processo. Confira de quem cobrar.".to_owned());
    }
    fees.due.push(FeeQueueRow {
        fee: FeeKey::new(case.id, due.source).code(),
        client_id: client.id,
        client_name: client.name.clone(),
        legal_case_id: case.id,
        case_label: case.label.clone(),
        description: due.description,
        due_on,
        amount_cents: due.amount_cents.to_string(),
        notes,
    });
}

async fn cases_with_fees(firm_id: i64) -> laravel::Result<Vec<CaseRow>> {
    db::query!(
        "SELECT lc.id, COALESCE(lc.case_number, lc.title) AS label, lc.contact_id AS client_id
         FROM legal_cases lc LEFT JOIN contacts c ON c.firm_id=lc.firm_id AND c.id=lc.contact_id
         WHERE lc.firm_id={firm_id}
           AND EXISTS(SELECT 1 FROM case_fee_agreements a WHERE a.firm_id=lc.firm_id AND a.legal_case_id=lc.id)
         ORDER BY c.name, lc.id"
    )
    .select_as::<CaseRow>()
    .await
}

/// The clients of these cases, and who agreed their fees.
async fn clients_of(
    firm_id: i64,
    books: &BTreeMap<i64, FeeBook>,
    cases: &[CaseRow],
) -> laravel::Result<BTreeMap<i64, Client>> {
    let planned = books.values().flat_map(|book| &book.instalments);
    let planned = planned.filter_map(|part| part.client_id);
    let agreed = books.values().flat_map(FeeBook::clients);
    let own = cases.iter().filter_map(|case| case.client_id);
    let ids: Vec<i64> = agreed.chain(planned).chain(own).collect();
    if ids.is_empty() {
        return Ok(BTreeMap::new());
    }
    let clients = db::query!("SELECT id,name,contact_type FROM contacts WHERE firm_id={firm_id} AND id IN ({...ids})")
        .select_as::<Client>()
        .await?;
    Ok(clients.into_iter().map(|client| (client.id, client)).collect())
}

/// The case of a fee, for a caller that checks who may see it.
pub async fn fee_case(firm_id: i64, fee: FeeKey) -> laravel::Result<i64> {
    db::transaction(async |tx| fee_case_tx(tx, firm_id, fee).await).await
}

async fn fee_case_tx(tx: &mut Transaction<'_>, firm_id: i64, fee: FeeKey) -> laravel::Result<i64> {
    match fee {
        FeeKey::Month { case_id, .. } => Ok(case_id),
        FeeKey::Instalment(id) => fee_billing::instalment_case_tx(tx, firm_id, id).await,
    }
}

/// Puts a due month or instalment on the draft. The caller holds the firm's lock, so of two people who bill the same
/// one at once, the second finds it taken.
pub(super) async fn add_fee_item_tx(
    tx: &mut Transaction<'_>,
    (firm_id, client_id): (i64, i64),
    invoice_id: i64,
    fee: FeeKey,
    created_by: i64,
) -> laravel::Result<()> {
    let case_id = fee_case_tx(tx, firm_id, fee).await?;
    let contact = case_contact_tx(tx, firm_id, case_id).await?;
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date();
    let book = fee_billing::book_tx(tx, firm_id, case_id).await?;
    let mut due = book.due(today).into_iter();
    let due = due.find(|due| due.source == fee.source()).ok_or_else(|| {
        field_error(
            "fees",
            "Este honorário já está em outra fatura, ou a cobrança dele mudou. Atualize a página e confira.",
        )
    })?;
    if due.client_id.or(contact) != Some(client_id) {
        return Err(laravel::abort(404));
    }
    let item_id = insert_fee_item_tx(tx, (firm_id, invoice_id, case_id), &due).await?;
    let metadata = json!({"kind":"honorario","item_id":item_id});
    audit_tx(
        tx,
        firm_id,
        created_by,
        "finance.invoice.item_added",
        invoice_id,
        metadata,
    )
    .await
}

/// The client of the case, which stays the same until the end of the transaction.
async fn case_contact_tx(tx: &mut Transaction<'_>, firm_id: i64, case_id: i64) -> laravel::Result<Option<i64>> {
    tx.query("SELECT contact_id FROM legal_cases WHERE firm_id=$1 AND id=$2 FOR UPDATE")
        .bind(firm_id)
        .bind(case_id)
        .scalar::<Option<i64>>()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

async fn insert_fee_item_tx(
    tx: &mut Transaction<'_>,
    (firm_id, invoice_id, case_id): (i64, i64, i64),
    due: &Due,
) -> laravel::Result<i64> {
    let (month, instalment) = match due.source {
        Source::Month(month) => (Some(month.first_day()), None),
        Source::Instalment(id) => (None, Some(id)),
    };
    tx.query(
        "INSERT INTO invoice_items(firm_id,invoice_id,kind,description,amount_cents,reservation_active,
           fee_case_id,fee_month,fee_instalment_id,fee_subtracted_cents,legal_case_id_snapshot,case_number_snapshot)
         SELECT $1,$2,'honorario',$3,$4,true,lc.id,$5,$6,$8,lc.id,
           CASE WHEN lc.is_sealed THEN 'Processo restrito' ELSE lc.case_number END
         FROM legal_cases lc WHERE lc.firm_id=$1 AND lc.id=$7 RETURNING id",
    )
    .bind(firm_id)
    .bind(invoice_id)
    .bind(crypt::encrypt_string(&due.description)?)
    .bind(due.amount_cents)
    .bind(month)
    .bind(instalment)
    .bind(case_id)
    .bind(due.subtracted_cents)
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(404))
}

type FeeItem = (i64, Option<Date>, Option<i64>, i64, i64);

/// A month or instalment on a draft, with its amount and what was left out of it.
type Held = (Source, i64, i64);

/// Refuses to issue a fee that could not be put on this invoice today as it stands on the draft: another amount or
/// kind was agreed, the plan or the client changed, or the case was closed before that month.
pub(super) async fn ensure_fees_hold_tx(
    tx: &mut Transaction<'_>,
    (firm_id, invoice_id, client_id): (i64, i64, i64),
) -> laravel::Result<()> {
    let items = tx
        .query(
            "SELECT fee_case_id,fee_month,fee_instalment_id,amount_cents,fee_subtracted_cents FROM invoice_items
             WHERE firm_id=$1 AND invoice_id=$2 AND kind='honorario' ORDER BY fee_case_id,id",
        )
        .bind(firm_id)
        .bind(invoice_id)
        .select_as::<FeeItem>()
        .await?;
    let mut cases = BTreeMap::<i64, Vec<Held>>::new();
    for (case_id, month, instalment, amount, left_out) in items {
        let month = month.map(|day| Source::Month(Month::of(day)));
        let source = month.or(instalment.map(Source::Instalment));
        let source = source.ok_or_else(|| laravel::abort(500))?;
        cases.entry(case_id).or_default().push((source, amount, left_out));
    }
    for (case_id, held) in cases {
        if !still_due_tx(tx, (firm_id, case_id, client_id), &held).await? {
            return Err(field_error(
                "time_entry_ids",
                "O honorário combinado, a cobrança dele ou o cliente mudou depois deste rascunho. Exclua o rascunho e confira a fila.",
            ));
        }
    }
    Ok(())
}

/// The queue would offer each of these, for this client and this amount, if the draft were not there.
async fn still_due_tx(
    tx: &mut Transaction<'_>,
    (firm_id, case_id, client_id): (i64, i64, i64),
    held: &[Held],
) -> laravel::Result<bool> {
    // Without a lock: sealing a case locks it before its items, and this invoice holds the items already.
    let contact = tx
        .query("SELECT contact_id FROM legal_cases WHERE firm_id=$1 AND id=$2")
        .bind(firm_id)
        .bind(case_id)
        .scalar::<Option<i64>>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let mut book = fee_billing::book_tx(tx, firm_id, case_id).await?;
    let sources: Vec<Source> = held.iter().map(|(source, ..)| *source).collect();
    book.release(&sources);
    let due = book.due(laravel::now().in_tz("America/Sao_Paulo")?.date());
    let offers = |(source, amount, left_out): &Held| {
        due.iter().any(|due| {
            let same = due.source == *source && due.amount_cents == *amount && due.subtracted_cents == *left_out;
            same && due.client_id.or(contact) == Some(client_id)
        })
    };
    Ok(held.iter().all(offers))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fee_is_named_by_its_code() {
        for code in ["mensal:7:2027-03", "parcela:12"] {
            assert_eq!(FeeKey::parse(code).map(FeeKey::code).as_deref(), Some(code));
        }
        for wrong in [
            "mensal:7",
            "mensal:7:2027-13",
            "mensal:x:2027-03",
            "parcela:",
            "outro:1",
            "",
        ] {
            assert_eq!(FeeKey::parse(wrong), None, "{wrong}");
        }
    }
}
