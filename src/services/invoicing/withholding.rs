//! What a company withholds from the fee it pays (#45, #473, ADR 0039).

use laravel::db::{self, Transaction};

use super::public_body::{PayerAnswers, PublicRule, rule_of};
use super::typed_withholding::{TypedAmount, TypedField, typed_field, typed_refusal, with_typed_amount};
use crate::services::nfse::{self, TaxStart, fee_rules::FeeFacts, fee_rules::MissingAnswer};

/// IRRF of professional services: 1.5% (RIR/2018, art. 714; IN RFB 2.356/2026, art. 3).
pub(super) const IRRF_BPS: i32 = 150;
/// CSLL, the only social contribution left: 1% (Lei 10.833/2003, art. 31, as in LC 214/2025, art. 509).
const CSLL_BPS: i32 = 100;
/// A withheld tax of up to R$ 10.00 is waived, for each payment (IN RFB 2.356/2026, art. 135).
pub(super) const WAIVED_CENTS: i64 = 1_000;
const MISSING_CLIENT_SIMPLES: &str = "Informe se o cliente é optante pelo Simples Nacional na classificação fiscal do cliente (neste rascunho ou na fila de faturamento). Empresas do Simples Nacional são dispensadas de reter IRRF e CSLL (IN RFB 2.356/2026, art. 27).";

/// Whether the payer is a public-law body: true when the draft checkbox is ticked or when the
/// client's stored `public_body_level` names a government (`1` to `4`, i.e., neither `None` nor `"0"`).
pub fn is_public_body_payer(draft_flag: bool, public_body_level: Option<&str>) -> bool {
    draft_flag || matches!(public_body_level, Some(level) if !level.is_empty() && level != "0")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Withholding {
    pub irrf_cents: i64,
    pub csll_cents: i64,
    pub iss_cents: i64,
    /// Rate behind `iss_cents`; `None` when no ISS was withheld.
    pub iss_rate_bps: Option<i32>,
    /// `false` when the invoice is older than the new rules, so PIS, COFINS and CSLL were not calculated.
    pub contributions_calculated: bool,
    /// `false` when the typed amount replaces the IRRF, or when ActaZ has no rule for it.
    pub irrf_calculated: bool,
    /// Federal taxes that ActaZ does not calculate, as a person typed them (#485). Never a calculated tax.
    pub typed_cents: Option<i64>,
    /// The rule behind the IRRF and the CSLL when the payer has rates of its own; `None` for any other amount.
    pub rule: Option<PublicRule>,
}

impl Withholding {
    pub(super) const NONE: Self = Self {
        irrf_cents: 0,
        csll_cents: 0,
        iss_cents: 0,
        iss_rate_bps: None,
        contributions_calculated: true,
        irrf_calculated: true,
        typed_cents: None,
        rule: None,
    };

    pub const fn total_cents(&self) -> i64 {
        let typed = match self.typed_cents {
            Some(cents) => cents,
            None => 0,
        };
        self.irrf_cents + self.csll_cents + self.iss_cents + typed
    }
}

/// IRRF and CSLL of a fee that a company pays to a firm outside Simples, before ISS.
///
/// Until the new rules start, the client also withholds PIS, COFINS and CSLL together: 4.65% (CSLL 1%, COFINS 3%, PIS
/// 0.65%; Lei 10.833/2003, arts. 30 and 31). The STF kept the regime of 2026 until 2027-02-28 (ADIs 8.053 and 8.071 of
/// 2026-12-21). ActaZ does not have that rule, so it calculates none of the three and says so.
// The base is the whole fee, with the CBS and IBS that the note states apart: the IRRF is on the amounts paid (IN RFB
// 2.356/2026, art. 3), the CSLL on the gross value of the note (art. 6), and neither takes the two taxes out.
pub fn federal_withholding(gross_cents: i64, issued_on: &str, start: TaxStart) -> Withholding {
    let contributions_calculated = start.covers(issued_on);
    let (irrf_cents, csll_cents) = ordinary_amounts(gross_cents);
    Withholding {
        irrf_cents,
        csll_cents: if contributions_calculated { csll_cents } else { 0 },
        contributions_calculated,
        ..Withholding::NONE
    }
}

/// IRRF and CSLL of an ordinary company; each one is waived alone.
pub(super) fn ordinary_amounts(gross_cents: i64) -> (i64, i64) {
    let above_waiver = |bps: i32| {
        Some(round_bps(gross_cents, bps))
            .filter(|tax| *tax > WAIVED_CENTS)
            .unwrap_or(0)
    };
    (above_waiver(IRRF_BPS), above_waiver(CSLL_BPS))
}

/// The fee of one invoice, and what decides its taxes.
pub(super) struct TaxedFee<'a> {
    pub(super) firm_id: i64,
    pub(super) client_contact_id: i64,
    pub(super) gross_cents: i64,
    /// First day of the month of the services (`YYYY-MM-DD`).
    pub(super) competence_month: &'a str,
    pub(super) issued_on: &'a str,
    pub(super) public_body_payer: bool,
    pub(super) typed: Option<TypedAmount>,
}

#[derive(db::FromRow)]
pub(super) struct FirmFiscal {
    pub(super) legal_form: String,
    pub(super) tax_regime: String,
    iss_withheld: bool,
    iss_fixo: bool,
}

#[derive(db::FromRow)]
pub(super) struct PayerFiscal {
    pub(super) is_company: bool,
    is_simples_nacional: Option<bool>,
    pub(super) public_body_level: Option<String>,
    pub(super) federal_state_company: Option<bool>,
    pub(super) csll_agreement: Option<bool>,
    /// The three answers above are about a CNPJ, so without one there are none.
    pub(super) has_cnpj: bool,
    /// See `PayerView::revision`.
    pub(super) revision: Option<String>,
}

impl PayerFiscal {
    fn answers(&self) -> PayerAnswers<'_> {
        PayerAnswers {
            public_body_level: self.public_body_level.as_deref(),
            federal_state_company: self.federal_state_company,
            csll_agreement: self.csll_agreement,
        }
    }

    /// A public body, by the box of the draft or by the client's answer, or a company of the Union.
    pub(super) fn has_own_rates(&self, box_ticked: bool) -> bool {
        self.federal_state_company == Some(true) || is_public_body_payer(box_ticked, self.public_body_level.as_deref())
    }
}

/// Withholding of an invoice. Shared with the read-only preview (#72) so the preview can never drift from what `emit`
/// stores. The inner error is what a person must answer first, in Portuguese: ActaZ never falls back to another base.
pub(super) async fn withholding_for(
    tx: &mut Transaction<'_>,
    fee: &TaxedFee<'_>,
) -> laravel::Result<Result<Withholding, String>> {
    let (firm, payer) = load_parties(tx, fee).await?;
    let start = nfse::tax_start().await?;
    let Some(typed) = fee.typed else {
        return calculated_tx(tx, fee, &firm, payer.as_ref(), start).await;
    };
    let field = typed_field(&firm, payer.as_ref(), fee);
    if let Some(refusal) = typed_refusal(typed, field, fee, start) {
        return Ok(Err(refusal));
    }
    let calculated = calculated_tx(tx, fee, &firm, payer.as_ref(), start).await?;
    Ok(calculated.and_then(|tax| with_typed_amount(tax, typed, fee.gross_cents)))
}

/// What ActaZ calculates on its own, before any typed amount.
async fn calculated_tx(
    tx: &mut Transaction<'_>,
    fee: &TaxedFee<'_>,
    firm: &FirmFiscal,
    payer: Option<&PayerFiscal>,
    start: TaxStart,
) -> laravel::Result<Result<Withholding, String>> {
    // TODO(#50): autonomous-lawyer IRPF/INSS calculations remain with the tomador and RPA workflow.
    let own_rates = start.covers(fee.issued_on) && payer.is_some_and(|p| p.has_own_rates(fee.public_body_payer));
    let calculates = fee.gross_cents > 0 && firm.legal_form != "autonomo_pf";
    let Some(payer) = payer.filter(|payer| calculates && (payer.is_company || own_rates)) else {
        return Ok(Ok(Withholding::NONE));
    };
    if firm.tax_regime == "simples_nacional" {
        return Ok(Ok(Withholding {
            rule: own_rates.then_some(PublicRule::FirmInSimples),
            ..Withholding::NONE
        }));
    }
    let mut tax = match federal_for_payer(fee, payer, start) {
        Ok(tax) => tax,
        Err(missing) => return Ok(Err(missing)),
    };
    if !firm.iss_withheld || firm.iss_fixo {
        return Ok(Ok(tax));
    }
    withheld_iss_tx(tx, fee, payer, start, &mut tax).await
}

/// IRRF and CSLL by the rule of whoever pays. A typed amount of a public body replaces both, so nothing is asked for it.
fn federal_for_payer(fee: &TaxedFee<'_>, payer: &PayerFiscal, start: TaxStart) -> Result<Withholding, String> {
    if fee.typed.is_some_and(|typed| typed.field == TypedField::PublicBody) {
        return Ok(Withholding::NONE);
    }
    let ordinary = federal_withholding(fee.gross_cents, fee.issued_on, start);
    // TODO(legal): art. 27 of IN RFB 2.356/2026 dispenses a client in Simples from the IRRF. Whether it already counts for
    // invoices from before the new rules start (January and February 2027) is an open question (#519). Until it is
    // answered the IRRF stays as it is, and `clientSimplesHint` on the screen says so.
    if !start.covers(fee.issued_on) {
        return Ok(ordinary);
    }
    if let Some(rule) = rule_of(fee.public_body_payer, payer.answers(), fee.gross_cents)? {
        let (irrf_cents, csll_cents) = rule.withheld(fee.gross_cents);
        return Ok(Withholding {
            irrf_cents,
            csll_cents,
            rule: Some(rule),
            ..Withholding::NONE
        });
    }
    ordinary_for_client(ordinary, payer.is_simples_nacional)
}

/// Applies IN RFB 2.356/2026 art. 27 when the client's Simples Nacional status changes IRRF or CSLL.
fn ordinary_for_client(tax: Withholding, client_in_simples: Option<bool>) -> Result<Withholding, String> {
    if tax.irrf_cents == 0 && tax.csll_cents == 0 {
        return Ok(tax);
    }
    match client_in_simples {
        Some(true) => Ok(Withholding::NONE),
        Some(false) => Ok(tax),
        None => Err(MISSING_CLIENT_SIMPLES.to_owned()),
    }
}

async fn withheld_iss_tx(
    tx: &mut Transaction<'_>,
    fee: &TaxedFee<'_>,
    payer: &PayerFiscal,
    start: TaxStart,
    tax: &mut Withholding,
) -> laravel::Result<Result<Withholding, String>> {
    let settings = nfse::load_settings_tx(tx, fee.firm_id).await?;
    let facts = FeeFacts {
        settings: &settings,
        fixed_iss: false,
        public_level: public_level(payer, fee.public_body_payer),
        competence_date: fee.competence_month,
        start,
    };
    Ok(match facts.withheld_iss(fee.gross_cents) {
        Ok(iss_cents) => {
            tax.iss_cents = iss_cents;
            tax.iss_rate_bps = settings.iss_rate_bps.filter(|_| iss_cents > 0);
            Ok(*tax)
        }
        Err(missing) => Err(missing_text(missing, fee.competence_month)),
    })
}

pub(super) async fn load_parties(
    tx: &mut Transaction<'_>,
    fee: &TaxedFee<'_>,
) -> laravel::Result<(FirmFiscal, Option<PayerFiscal>)> {
    let firm = tx
        .query("SELECT legal_form,tax_regime,iss_withheld,iss_fixo FROM firms WHERE id=$1")
        .bind(fee.firm_id)
        .select_one_as::<FirmFiscal>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let payer = tx
        .query(
            "SELECT c.is_company,c.is_simples_nacional,d.public_body_level,d.federal_state_company,d.csll_agreement,
                d.contact_id IS NOT NULL AS has_cnpj,
                (SELECT updated_at::text FROM finance_contact_documents WHERE firm_id=c.firm_id AND contact_id=c.id) AS revision
             FROM contacts c
             LEFT JOIN finance_contact_documents d
                ON d.firm_id=c.firm_id AND d.contact_id=c.id AND d.document_kind='cnpj'
             WHERE c.firm_id=$1 AND c.id=$2",
        )
        .bind(fee.firm_id)
        .bind(fee.client_contact_id)
        .select_one_as::<PayerFiscal>()
        .await?;
    Ok((firm, payer))
}

/// The government that pays, for the ISS. A company of the Union is none, whatever the box says. With the box and no
/// answer the client is still a public body; which government it is moves the ISS by one cent at most, and the note
/// refuses an invoice whose ISS is not its own.
fn public_level(payer: &PayerFiscal, box_ticked: bool) -> Option<&str> {
    match payer.public_body_level.as_deref() {
        _ if payer.federal_state_company == Some(true) => None,
        Some(level) if !level.is_empty() && level != "0" => Some(level),
        _ => box_ticked.then_some("2"),
    }
}

fn missing_text(missing: MissingAnswer, competence_month: &str) -> String {
    match missing {
        MissingAnswer::IssRate => "Informe a alíquota de ISS da prefeitura na \"Configuração de ISS\". Sem ela o ActaZ não calcula o ISS retido desta fatura.".to_owned(),
        MissingAnswer::Reduction => "Informe nas configurações de NFS-e o CST e o cClassTrib de IBS e CBS: alíquota cheia ou redução de 30% confirmada. Eles mudam o valor do serviço, e sem eles o ActaZ não calcula o ISS retido desta fatura.".to_owned(),
        MissingAnswer::YearRates => format!(
            "O ActaZ ainda não tem as alíquotas de CBS e IBS de {}, e sem elas não calcula o ISS retido desta fatura.",
            competence_month.get(..4).unwrap_or_default()
        ),
    }
}

/// Whether a public-law body pays, as the issued invoice stores it.
pub(super) async fn payer_public_body_tx(tx: &mut Transaction<'_>, fee: &TaxedFee<'_>) -> laravel::Result<bool> {
    let (_, payer) = load_parties(tx, fee).await?;
    Ok(payer.is_some_and(|payer| public_level(&payer, fee.public_body_payer).is_some()))
}

/// Fees and reimbursements of a draft, from the same items as emission: manual items and reserved time entries are fees.
pub(super) async fn draft_totals_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    invoice_id: i64,
) -> laravel::Result<(i64, i64)> {
    let totals = tx
        .query(
            "SELECT COALESCE(sum(amount_cents) FILTER (WHERE kind='manual' OR (kind<>'despesa' AND reservation_active)),0)::bigint,
                    COALESCE(sum(amount_cents) FILTER (WHERE kind='despesa'),0)::bigint
             FROM invoice_items WHERE firm_id=$1 AND invoice_id=$2",
        )
        .bind(firm_id)
        .bind(invoice_id)
        .select_one_as::<(i64, i64)>()
        .await?;
    Ok(totals.unwrap_or_default())
}

pub fn round_bps(cents: i64, basis_points: i32) -> i64 {
    ((i128::from(cents) * i128::from(basis_points) + 5_000) / 10_000) as i64
}
