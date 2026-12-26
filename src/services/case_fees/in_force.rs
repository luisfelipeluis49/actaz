//! Which versions of the agreements are in force, by the rule of the billing queue (`fee_billing::periods`, ADR 0099),
//! success fees included.
use std::collections::{BTreeMap, HashMap};

use super::*;
use crate::services::fee_billing::{
    FIXED, MONTHLY, StandingFee, Terms, mixes_clients, periods, read_versions, standing, ticked,
};
use laravel::time::civil::Date;

/// One fee of a case that is in force. A case can have several at once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CurrentTerms {
    pub legal_case_id: i64,
    pub fee_kind: String,
    pub amount_cents: Option<i64>,
    pub success_bps: Option<i32>,
    pub minimum_cents: Option<i64>,
}

/// The days of one stored version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Validity {
    pub from: Date,
    /// The first day without it.
    pub until: Option<Date>,
}

/// A stored version. No reference or clause is read.
#[derive(FromRow)]
struct VersionRow {
    id: i64,
    legal_case_id: i64,
    client_contact_id: Option<i64>,
    version: i32,
    fee_kind: String,
    amount_cents: Option<i64>,
    success_bps: Option<i32>,
    minimum_cents: Option<i64>,
    effective_on: Date,
    adds_to_previous: Option<bool>,
    replaced: Option<String>,
}

impl VersionRow {
    fn terms(&self) -> Terms {
        Terms {
            version: self.version,
            fee_kind: self.fee_kind.clone(),
            amount_cents: self.amount_cents.unwrap_or(0),
            effective_on: self.effective_on,
            adds: self.adds_to_previous,
            replaced: self.replaced.as_deref().map(read_versions),
            client_id: self.client_contact_id,
        }
    }

    fn current(&self) -> CurrentTerms {
        CurrentTerms {
            legal_case_id: self.legal_case_id,
            fee_kind: self.fee_kind.clone(),
            amount_cents: self.amount_cents,
            success_bps: self.success_bps,
            minimum_cents: self.minimum_cents,
        }
    }
}

/// The versions of one case or of all, by case and version.
async fn versions_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    case_id: Option<i64>,
) -> laravel::Result<BTreeMap<i64, Vec<VersionRow>>> {
    let rows = tx
        .query(
            "SELECT id,legal_case_id,client_contact_id,version,fee_kind,amount_cents,success_bps,minimum_cents,
               effective_on,adds_to_previous,array_to_string(replaced_versions,',') AS replaced
             FROM case_fee_agreements WHERE firm_id=$1 AND ($2::bigint IS NULL OR legal_case_id=$2)
             ORDER BY legal_case_id,version",
        )
        .bind(firm_id)
        .bind(case_id)
        .select_as::<VersionRow>()
        .await?;
    let mut cases = BTreeMap::<i64, Vec<VersionRow>>::new();
    for row in rows {
        cases.entry(row.legal_case_id).or_default().push(row);
    }
    Ok(cases)
}

/// Each version with its days. One that was replaced before it began has none.
fn validities(rows: &[VersionRow]) -> Vec<(&VersionRow, Validity)> {
    let terms: Vec<Terms> = rows.iter().map(VersionRow::terms).collect();
    let days = periods(&terms);
    let own = rows.iter().zip(days).filter(|(_, period)| !period.is_void());
    own.map(|(row, period)| {
        let days = Validity {
            from: row.effective_on,
            until: period.end,
        };
        (row, days)
    })
    .collect()
}

impl Validity {
    pub fn covers(&self, day: Date) -> bool {
        self.from <= day && self.until.is_none_or(|until| day < until)
    }
}

/// Every fee in force on `on`, by case and version.
pub async fn current_terms(firm_id: i64, on: Date) -> laravel::Result<Vec<CurrentTerms>> {
    let cases = db::transaction(async |tx| versions_tx(tx, firm_id, None).await).await?;
    let in_force = cases.values().flat_map(|rows| validities(rows));
    let in_force = in_force.filter(|(_, days)| days.covers(on));
    Ok(in_force.map(|(row, _)| row.current()).collect())
}

/// The days of every version that ever was in force, by the id of the agreement.
pub async fn agreement_validities(firm_id: i64) -> laravel::Result<HashMap<i64, Validity>> {
    let cases = db::transaction(async |tx| versions_tx(tx, firm_id, None).await).await?;
    let days = cases.values().flat_map(|rows| validities(rows));
    Ok(days.map(|(row, days)| (row.id, days)).collect())
}

/// The same for one case.
pub async fn case_validities(firm_id: i64, case_id: i64) -> laravel::Result<HashMap<i64, Validity>> {
    let cases = db::transaction(async |tx| versions_tx(tx, firm_id, Some(case_id)).await).await?;
    let days = cases.values().flat_map(|rows| validities(rows));
    Ok(days.map(|(row, days)| (row.id, days)).collect())
}

pub(crate) async fn is_in_force_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    (case_id, agreement_id): (i64, i64),
    on: Date,
) -> laravel::Result<bool> {
    let cases = versions_tx(tx, firm_id, Some(case_id)).await?;
    let mut days = cases.values().flat_map(|rows| validities(rows));
    Ok(days.any(|(row, days)| row.id == agreement_id && days.covers(on)))
}

/// The fees that a version agreed now can take the place of. `before`: only the versions older than this one count.
pub async fn standing_fees(firm_id: i64, case_id: i64, before: Option<i32>) -> laravel::Result<Vec<StandingFee>> {
    let terms = db::transaction(async |tx| terms_tx(tx, firm_id, case_id).await).await?;
    Ok(standing(&older(terms, before)))
}

pub(super) async fn terms_tx(tx: &mut Transaction<'_>, firm_id: i64, case_id: i64) -> laravel::Result<Vec<Terms>> {
    let cases = versions_tx(tx, firm_id, Some(case_id)).await?;
    Ok(cases.values().flatten().map(VersionRow::terms).collect())
}

fn older(terms: Vec<Terms>, before: Option<i32>) -> Vec<Terms> {
    let own = terms.into_iter();
    own.filter(|terms| before.is_none_or(|version| terms.version < version))
        .collect()
}

/// What a person said about the fees before a version.
#[derive(Debug, Clone, Copy)]
pub struct PreviousFee<'a> {
    /// On top of them, or in their place.
    pub adds: Option<bool>,
    /// The fees that it replaces, each by [`StandingFee::newest`]. Asked when more than one stands.
    pub replaced: &'a [i32],
}

/// A checked answer: `adds_to_previous` and `replaced_versions`.
pub(super) type Answer = (Option<bool>, Option<Vec<i32>>);

/// A new version, other than a success fee, says whether it replaces the fee before it: a monthly or fixed one, or, for
/// a new monthly or fixed fee, also the hours. A new price for hours replaces the old one, and so does a success fee.
pub(super) fn is_asked(terms: &[Terms], fee_kind: &str) -> bool {
    let counts =
        |own: &Terms| matches!(own.fee_kind.as_str(), FIXED | MONTHLY) || own.fee_kind == "hora" && fee_kind != "hora";
    fee_kind != "exito" && terms.iter().any(counts)
}

/// The form does not ask which fee ends when only one stands. A list comes from a form that was opened before a
/// colleague's version, and may name fees that ended since.
fn ensure_same_fee(fees: &[StandingFee], replaced: &[i32]) -> laravel::Result<()> {
    if replaced.is_empty() || ticked(fees, replaced).is_some() {
        return Ok(());
    }
    Err(field_error(
        "previous_fee",
        "Os honorários em vigor mudaram depois que você abriu este formulário. Confira quais valem e responda de novo.",
    ))
}

/// The answer in the way it is stored. `older` are the versions before the one that is answered for.
pub(super) fn checked_answer(older: &[Terms], said: PreviousFee<'_>) -> laravel::Result<Answer> {
    let Some(adds) = said.adds else {
        return Err(field_error(
            "previous_fee",
            "Diga se este valor substitui o anterior ou se soma a ele.",
        ));
    };
    let fees = standing(older);
    if adds {
        return Ok((Some(true), None));
    }
    if fees.len() < 2 {
        ensure_same_fee(&fees, said.replaced)?;
        return Ok((Some(false), None));
    }
    let versions = ticked(&fees, said.replaced).ok_or_else(|| {
        field_error(
            "replaced_versions",
            "Marque quais dos honorários em vigor esta versão substitui. Os outros continuam valendo.",
        )
    })?;
    Ok((Some(false), Some(versions)))
}

/// A month is one line of one invoice, so two clients cannot owe a monthly fee for the same days. `after` is `before`
/// with the new version or the new answer.
pub(super) fn ensure_one_payer(before: &[Terms], after: &[Terms]) -> laravel::Result<()> {
    if mixes_clients(after) && !mixes_clients(before) {
        return Err(field_error(
            "previous_fee",
            "Outro cliente combinou um honorário mensal que continuaria valendo, e um mês é cobrado de um só cliente. \
             Diga que esta versão substitui aquele honorário, e informe o valor total do mês.",
        ));
    }
    Ok(())
}

pub(super) fn older_than(terms: &[Terms], version: i32) -> Vec<Terms> {
    older(terms.to_vec(), Some(version))
}
