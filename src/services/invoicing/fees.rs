//! Agreed fees in the queue and on a draft (#519, ADR 0099). `fee_billing` says what is due.
use std::collections::HashMap;
use std::collections::hash_map::Entry;

use laravel::crypt;
use laravel::db::{self, Transaction};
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
}

/// What agreed fees have to bill now, and what stops the others.
#[derive(Debug, Default)]
pub struct AgreedFees {
    pub due: Vec<FeeQueueRow>,
    pub blocked: Vec<BlockedRow>,
    /// Cases whose fee in force is monthly or fixed, so their hours may already be paid by it.
    pub covered_cases: Vec<i64>,
}

#[derive(db::FromRow)]
struct CaseRow {
    id: i64,
    label: String,
    active: bool,
    client_id: Option<i64>,
    client_name: Option<String>,
    contact_type: Option<String>,
}

impl CaseRow {
    fn missing_client(&self) -> Option<&'static str> {
        match self.contact_type.as_deref() {
            Some("client") => None,
            Some(_) => Some("contato_lead"),
            None => Some("sem_contato"),
        }
    }

    fn blocked(&self, missing: &str, (done_on, amount_cents): (String, i64)) -> BlockedRow {
        BlockedRow {
            kind: "honorario".to_owned(),
            id: self.id,
            legal_case_id: self.id,
            case_label: self.label.clone(),
            client_id: self.client_id,
            client_name: self.client_name.clone(),
            missing: missing.to_owned(),
            done_on,
            minutes: None,
            amount_cents: amount_cents.to_string(),
        }
    }
}

pub async fn agreed_fees(firm_id: i64) -> laravel::Result<AgreedFees> {
    let books = fee_billing::books(firm_id).await?;
    let cases = cases_with_fees(firm_id).await?;
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date();
    let mut fees = AgreedFees::default();
    for case in &cases {
        let Some(book) = books.get(&case.id) else { continue };
        if book.is_kind(today, fee_billing::MONTHLY) || book.is_kind(today, fee_billing::FIXED) {
            fees.covered_cases.push(case.id);
        }
        // A closed case still bills what is due, but nobody is asked to plan a fee for it.
        if let Some(missing) = book.missing(today).filter(|_| case.active) {
            let amount = book.current(today).map_or(0, |terms| terms.amount_cents);
            fees.blocked.push(case.blocked(missing, (today.to_string(), amount)));
        }
        for due in book.due(today) {
            place(&mut fees, case, due, &today.to_string());
        }
    }
    Ok(fees)
}

/// Into the queue, or into what waits for a client.
fn place(fees: &mut AgreedFees, case: &CaseRow, due: Due, today: &str) {
    let due_on = due.due_on.map(|day| day.to_string());
    if let Some(missing) = case.missing_client() {
        let day = due_on.unwrap_or_else(|| today.to_owned());
        return fees.blocked.push(case.blocked(missing, (day, due.amount_cents)));
    }
    let (Some(client_id), Some(client_name)) = (case.client_id, case.client_name.clone()) else {
        return;
    };
    fees.due.push(FeeQueueRow {
        fee: FeeKey::new(case.id, due.source).code(),
        client_id,
        client_name,
        legal_case_id: case.id,
        case_label: case.label.clone(),
        description: due.description,
        due_on,
        amount_cents: due.amount_cents.to_string(),
    });
}

async fn cases_with_fees(firm_id: i64) -> laravel::Result<Vec<CaseRow>> {
    db::query!(
        "SELECT lc.id, COALESCE(lc.case_number, lc.title) AS label, lc.status IN ('active','suspended') AS active,
           c.id AS client_id, c.name AS client_name, c.contact_type
         FROM legal_cases lc LEFT JOIN contacts c ON c.firm_id=lc.firm_id AND c.id=lc.contact_id
         WHERE lc.firm_id={firm_id}
           AND EXISTS(SELECT 1 FROM case_fee_agreements a WHERE a.firm_id=lc.firm_id AND a.legal_case_id=lc.id)
         ORDER BY c.name, lc.id"
    )
    .select_as::<CaseRow>()
    .await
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
    let contact = tx
        .query("SELECT contact_id FROM legal_cases WHERE firm_id=$1 AND id=$2 FOR UPDATE")
        .bind(firm_id)
        .bind(case_id)
        .scalar::<Option<i64>>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if contact != Some(client_id) {
        return Err(laravel::abort(404));
    }
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date();
    let book = fee_billing::book_tx(tx, firm_id, case_id).await?;
    let mut due = book.due(today).into_iter();
    let due = due.find(|due| due.source == fee.source()).ok_or_else(|| {
        field_error(
            "fees",
            "Este honorário já está em outra fatura, ou a cobrança dele mudou. Atualize a página e confira.",
        )
    })?;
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
           fee_case_id,fee_month,fee_instalment_id,legal_case_id_snapshot,case_number_snapshot)
         SELECT $1,$2,'honorario',$3,$4,true,lc.id,$5,$6,lc.id,
           CASE WHEN lc.is_sealed THEN 'Processo restrito' ELSE COALESCE(lc.case_number,lc.title) END
         FROM legal_cases lc WHERE lc.firm_id=$1 AND lc.id=$7 RETURNING id",
    )
    .bind(firm_id)
    .bind(invoice_id)
    .bind(crypt::encrypt_string(&due.description)?)
    .bind(due.amount_cents)
    .bind(month)
    .bind(instalment)
    .bind(case_id)
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(404))
}

/// Refuses to issue a fee whose agreement or client changed after the draft was made.
pub(super) async fn ensure_fees_hold_tx(
    tx: &mut Transaction<'_>,
    (firm_id, invoice_id, client_id): (i64, i64, i64),
) -> laravel::Result<()> {
    let items = tx
        .query(
            "SELECT ii.fee_case_id,ii.fee_month,ii.amount_cents,lc.contact_id FROM invoice_items ii
             JOIN legal_cases lc ON lc.firm_id=ii.firm_id AND lc.id=ii.fee_case_id
             WHERE ii.firm_id=$1 AND ii.invoice_id=$2 AND ii.kind='honorario' ORDER BY ii.id",
        )
        .bind(firm_id)
        .bind(invoice_id)
        .select_as::<(i64, Option<laravel::time::civil::Date>, i64, Option<i64>)>()
        .await?;
    let mut books = HashMap::<i64, FeeBook>::new();
    for (case_id, month, amount, contact) in items {
        if contact != Some(client_id) {
            return Err(laravel::abort(404));
        }
        let book = match books.entry(case_id) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(new) => new.insert(fee_billing::book_tx(tx, firm_id, case_id).await?),
        };
        let agreed = |month| book.month_amount(Month::of(month));
        // The amount of a billed instalment cannot change.
        if month.is_some_and(|month| agreed(month) != Some(amount)) {
            return Err(field_error(
                "time_entry_ids",
                "O honorário mensal combinado mudou depois deste rascunho. Exclua o rascunho e crie outro.",
            ));
        }
    }
    Ok(())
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
