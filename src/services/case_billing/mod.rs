//! Each case's billing position (#438), read from the finance services so every figure equals the screen
//! that acts on it: fee terms (#42), unbilled hours and expenses (#43, #44, #45) and receivable titles (#47).
//!
//! A case the viewer may not open, and every sealed case, is only counted and summed: no id, title, number
//! or client leaves this module for it (ADR 0039).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use laravel::db;
use laravel::time::civil::Date;

use crate::models::LegalCase;
use crate::services::case_fees::{self, CurrentTerms};
use crate::services::{case_expenses, invoicing};

mod shares;
mod view;

pub use shares::{Share, receivable_shares, titles_touching};
pub use view::*;

/// Integer cents and minutes of one case, or of a group of them.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Figures {
    pub minutes: i64,
    pub time_cents: i64,
    pub expense_cents: i64,
    pub invoiced_cents: i64,
    pub received_cents: i64,
    pub open_cents: i64,
}

impl Figures {
    pub fn add(&mut self, other: &Figures) {
        self.minutes += other.minutes;
        self.time_cents += other.time_cents;
        self.expense_cents += other.expense_cents;
        self.invoiced_cents += other.invoiced_cents;
        self.received_cents += other.received_cents;
        self.open_cents += other.open_cents;
    }

    pub fn to_bill_cents(&self) -> i64 {
        self.time_cents + self.expense_cents
    }
}

/// A case the viewer may see in full.
pub struct CasePosition {
    pub case_id: i64,
    pub title: String,
    pub case_number: Option<String>,
    pub client_id: Option<i64>,
    pub client_name: Option<String>,
    /// Every fee in force, by version. They add up.
    pub terms: Vec<CurrentTerms>,
    pub figures: Figures,
}

pub struct Positions {
    pub cases: Vec<CasePosition>,
    /// Cases the viewer may not open, and sealed ones: how many have something, and the sum.
    pub restricted_count: usize,
    pub restricted: Figures,
    /// Receivables that belong to no case, by client (`None`: no client either).
    pub unassigned: BTreeMap<Option<i64>, Figures>,
}

/// Every case of the firm as this user may see it. `with_unbilled` is for finance managers: the invoicing
/// screen shows the queue of hours and expenses to nobody else, so neither does this.
pub async fn positions(firm_id: i64, user_id: i64, with_unbilled: bool, today: Date) -> laravel::Result<Positions> {
    let mut ledger = HashMap::<i64, Figures>::new();
    if with_unbilled {
        add_unbilled(firm_id, &mut ledger).await?;
    }
    let unassigned = add_billed(firm_id, &mut ledger).await?;
    let cases = visible_positions(firm_id, user_id, today, &mut ledger).await?;
    let hidden: BTreeSet<i64> = ledger.keys().copied().collect();
    let mut restricted = Figures::default();
    ledger.values().for_each(|figures| restricted.add(figures));
    // Hours are never shown or summed for restricted work: beside its amount they would give a masked rate.
    restricted.minutes = 0;
    Ok(Positions {
        cases,
        restricted_count: hidden.len(),
        restricted,
        unassigned,
    })
}

/// What waits for an invoice, summed by case in SQL: the hours and expenses of the invoicing queues, and those that the
/// invoicing screen lists as lacking something.
async fn add_unbilled(firm_id: i64, ledger: &mut HashMap<i64, Figures>) -> laravel::Result<()> {
    for (case_id, minutes, cents) in invoicing::unbilled_time_by_case(firm_id).await? {
        let figures = ledger.entry(case_id).or_default();
        figures.minutes += minutes;
        figures.time_cents += cents;
    }
    for (case_id, cents) in case_expenses::unbilled_reimbursable_by_case(firm_id).await? {
        ledger.entry(case_id).or_default().expense_cents += cents;
    }
    Ok(())
}

/// Receivable titles, summed by case; what belongs to no case comes back by client.
async fn add_billed(
    firm_id: i64,
    ledger: &mut HashMap<i64, Figures>,
) -> laravel::Result<BTreeMap<Option<i64>, Figures>> {
    let mut unassigned = BTreeMap::<Option<i64>, Figures>::new();
    for share in receivable_shares(firm_id).await? {
        let figures = match share.case_id {
            Some(case_id) => ledger.entry(case_id).or_default(),
            None => unassigned.entry(share.contact_id).or_default(),
        };
        figures.invoiced_cents += share.invoiced_cents;
        figures.received_cents += share.received_cents;
        figures.open_cents += share.open_cents;
    }
    Ok(unassigned)
}

/// The unsealed cases the user may open, each taking its figures out of the ledger.
async fn visible_positions(
    firm_id: i64,
    user_id: i64,
    today: Date,
    ledger: &mut HashMap<i64, Figures>,
) -> laravel::Result<Vec<CasePosition>> {
    let cases = LegalCase::query()
        .filter(LegalCase::disclosure_visibility(user_id, firm_id) & LegalCase::is_sealed.eq(false))
        .get()
        .await?;
    let names = client_names(firm_id, &cases).await?;
    let mut terms = HashMap::<i64, Vec<CurrentTerms>>::new();
    for fee in case_fees::current_terms(firm_id, today).await? {
        terms.entry(fee.legal_case_id).or_default().push(fee);
    }
    Ok(cases
        .into_iter()
        .map(|case| {
            let text = case.text();
            CasePosition {
                case_id: case.id,
                title: text.title,
                case_number: text.case_number,
                client_id: case.contact_id,
                client_name: case.contact_id.and_then(|id| names.get(&id).cloned()),
                terms: terms.remove(&case.id).unwrap_or_default(),
                figures: ledger.remove(&case.id).unwrap_or_default(),
            }
        })
        .collect())
}

/// The names of these cases' clients, and of no other contact.
async fn client_names(firm_id: i64, cases: &[LegalCase]) -> laravel::Result<HashMap<i64, String>> {
    let wanted: BTreeSet<i64> = cases.iter().filter_map(|case| case.contact_id).collect();
    if wanted.is_empty() {
        return Ok(HashMap::new());
    }
    let ids: Vec<i64> = wanted.into_iter().collect();
    Ok(
        db::query!("SELECT id,name FROM contacts WHERE firm_id={firm_id} AND id IN ({...ids})")
            .select_as::<(i64, String)>()
            .await?
            .into_iter()
            .collect(),
    )
}
