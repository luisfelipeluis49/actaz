//! What a payer with rates of its own withholds from a fee: a federal body, a company of the Union, a state or a city
//! (#479, ADR 0039). IN RFB 2.356/2026, in force since 2027-01-01.

use super::withholding::{WAIVED_CENTS, round_bps};

/// Legal services are in the row "Demais serviços" of annex X, revenue code 6190: 4.8% of IRRF and 1% of CSLL.
const IRRF_BPS: i32 = 480;
const CSLL_BPS: i32 = 100;

const MISSING_GOVERNMENT: &str = "O rascunho diz que um órgão público paga esta fatura. Informe em \"Quem paga\", neste rascunho, de qual governo ele é: a retenção da União é diferente da de estados e municípios (IN RFB 2.356/2026, arts. 13 e 15).";
const MISSING_AGREEMENT: &str = "Informe em \"Quem paga\", neste rascunho, se o estado ou município tem convênio com a União para reter a CSLL. Com convênio ele retém também 1% de CSLL (IN RFB 2.356/2026, art. 17). O órgão que paga sabe responder.";
const BOX_AGAINST_ANSWER: &str = "O rascunho diz que um órgão público paga esta fatura, mas os dados do cliente dizem que ele não é um. Corrija \"Quem paga\" neste rascunho, ou exclua o rascunho e crie outro sem marcar \"Órgão público pagador\".";

/// The answers about who pays. They belong to the client's CNPJ.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PayerAnswers<'a> {
    /// See `ClientDetails::public_body_level`.
    pub public_body_level: Option<&'a str>,
    pub federal_state_company: Option<bool>,
    pub csll_agreement: Option<bool>,
}

/// The rule an invoice was issued with, when it is not the one of an ordinary company.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PublicRule {
    /// Union: its bodies, autarchies and foundations (art. 13, I to III).
    FederalBody,
    /// A public company or mixed-capital company of the Union, or another company that it controls and that must use Siafi
    /// (art. 13, IV to VI). It is not a public-law body for the note.
    FederalStateCompany,
    /// A state, the Federal District or a city: IRRF only (art. 15).
    StateOrCity,
    /// The same with an agreement with the Union: CSLL as well (art. 17).
    StateOrCityWithAgreement,
    /// Nothing is withheld from a firm in Simples Nacional, whoever pays (art. 22, XI).
    FirmInSimples,
}

impl PublicRule {
    pub const fn code(self) -> &'static str {
        match self {
            Self::FederalBody => "uniao",
            Self::FederalStateCompany => "estatal_federal",
            Self::StateOrCity => "estado_municipio",
            Self::StateOrCityWithAgreement => "estado_municipio_convenio",
            Self::FirmInSimples => "escritorio_simples",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        [
            Self::FederalBody,
            Self::FederalStateCompany,
            Self::StateOrCity,
            Self::StateOrCityWithAgreement,
            Self::FirmInSimples,
        ]
        .into_iter()
        .find(|rule| rule.code() == code)
    }

    /// IRRF and CSLL in cents. The base is the whole fee (arts. 14, 16 and 18).
    // Bodies, autarchies and foundations of the Union pay through Siafi, where art. 135 has no waiver. A professional
    // council does not use it, and `rule_notes` says so.
    pub(crate) fn withheld(self, gross_cents: i64) -> (i64, i64) {
        let (irrf, csll) = (round_bps(gross_cents, IRRF_BPS), round_bps(gross_cents, CSLL_BPS));
        match self {
            Self::FederalBody => (irrf, csll),
            // One payment with one code: the two rates are waived together (art. 135, § 1, III).
            Self::FederalStateCompany if irrf + csll <= WAIVED_CENTS => (0, 0),
            Self::FederalStateCompany => (irrf, csll),
            // The IRRF of a state or city has no waiver (art. 135, § 2).
            Self::StateOrCity => (irrf, 0),
            Self::StateOrCityWithAgreement => (irrf, waived_alone(csll)),
            Self::FirmInSimples => (0, 0),
        }
    }

    const fn basis(self) -> &'static str {
        match self {
            Self::FederalBody => {
                "Órgão público federal: retém 4,8% de IRRF e 1% de CSLL sobre os honorários (IN RFB 2.356/2026, arts. 13 e 14, código 6190)."
            }
            Self::FederalStateCompany => {
                "Empresa estatal federal: retém 4,8% de IRRF e 1% de CSLL sobre os honorários (IN RFB 2.356/2026, arts. 13 e 14, código 6190)."
            }
            Self::StateOrCity => {
                "Estado, Distrito Federal ou município: retém 4,8% de IRRF sobre os honorários, mesmo em valor pequeno (IN RFB 2.356/2026, arts. 15 e 16). A CSLL só é retida por quem tem convênio com a União (art. 17)."
            }
            Self::StateOrCityWithAgreement => {
                "Estado, Distrito Federal ou município com convênio com a União: retém 4,8% de IRRF e, acima de R$ 10,00, 1% de CSLL sobre os honorários (IN RFB 2.356/2026, arts. 15 a 18)."
            }
            Self::FirmInSimples => {
                "O escritório é optante pelo Simples Nacional: o pagador não retém IRRF nem CSLL, se receber a declaração do escritório (IN RFB 2.356/2026, arts. 22 e 23)."
            }
        }
    }
}

fn waived_alone(tax_cents: i64) -> i64 {
    if tax_cents > WAIVED_CENTS { tax_cents } else { 0 }
}

/// IRRF rate behind an amount, for its label.
pub const fn irrf_rate_bps(rule: Option<PublicRule>) -> i32 {
    match rule {
        Some(_) => IRRF_BPS,
        None => super::withholding::IRRF_BPS,
    }
}

/// The rule for this payer; `None` for an ordinary company. The error is what a person must answer first, in
/// Portuguese. `box_ticked` is the draft's "a public body pays".
pub(super) fn rule_of(
    box_ticked: bool,
    payer: PayerAnswers<'_>,
    gross_cents: i64,
) -> Result<Option<PublicRule>, String> {
    if payer.federal_state_company == Some(true) {
        return Ok(Some(PublicRule::FederalStateCompany));
    }
    match payer.public_body_level {
        Some("1") => Ok(Some(PublicRule::FederalBody)),
        Some("2" | "3" | "4") => state_or_city(payer.csll_agreement, gross_cents).map(Some),
        Some(_) if box_ticked => Err(BOX_AGAINST_ANSWER.to_owned()),
        None if box_ticked => Err(MISSING_GOVERNMENT.to_owned()),
        // A professional council is a federal autarchy, level 1. The OAB is not part of the administration (STF, Tema
        // 1.054) and withholds like a company. The form says so.
        _ => Ok(None),
    }
}

/// The agreement only matters when it changes an amount.
fn state_or_city(agreement: Option<bool>, gross_cents: i64) -> Result<PublicRule, String> {
    match agreement {
        Some(true) => Ok(PublicRule::StateOrCityWithAgreement),
        Some(false) => Ok(PublicRule::StateOrCity),
        None if waived_alone(round_bps(gross_cents, CSLL_BPS)) == 0 => Ok(PublicRule::StateOrCity),
        None => Err(MISSING_AGREEMENT.to_owned()),
    }
}

/// IRRF and CSLL that today's answers give to a fee issued with the rule `used`. `None` when they cannot tell: the
/// client was never asked, or an ordinary company was billed as one.
pub fn withheld_now(gross_cents: i64, used: Option<PublicRule>, payer: PayerAnswers<'_>) -> Option<(i64, i64)> {
    let agreement = payer
        .csll_agreement
        .or(Some(used == Some(PublicRule::StateOrCityWithAgreement)));
    let payer = PayerAnswers {
        csll_agreement: agreement,
        ..payer
    };
    match rule_of(false, payer, gross_cents).ok()? {
        // An invoice of a federal body can still have the waiver of up to R$ 10.00. A professional council may waive, so
        // such a fee is not told apart.
        Some(PublicRule::FederalBody) if used == Some(PublicRule::FederalBody) && small_federal(gross_cents) => None,
        Some(rule) => Some(rule.withheld(gross_cents)),
        None => {
            payer.public_body_level.and(used)?;
            Some(super::withholding::ordinary_amounts(gross_cents))
        }
    }
}

/// Whether IRRF and CSLL of a federal payer add up to no more than the waiver.
fn small_federal(gross_cents: i64) -> bool {
    round_bps(gross_cents, IRRF_BPS) + round_bps(gross_cents, CSLL_BPS) <= WAIVED_CENTS
}

/// Rates and articles behind the amounts, for the client's own document.
pub fn rule_basis(rule: Option<PublicRule>, nothing_withheld: bool) -> Option<&'static str> {
    match rule? {
        // Only an invoice that was issued with the waiver, which a federal body no longer gets, or a fee of a few cents.
        PublicRule::FederalBody if nothing_withheld => Some(
            "Órgão público federal: esta fatura foi emitida sem retenção de IRRF e CSLL, porque a retenção não passava de R$ 10,00 (IN RFB 2.356/2026, art. 135).",
        ),
        PublicRule::FederalStateCompany if nothing_withheld => Some(
            "Empresa estatal federal: a retenção de IRRF e CSLL não passa de R$ 10,00 e é dispensada (IN RFB 2.356/2026, art. 135).",
        ),
        rule => Some(rule.basis()),
    }
}

/// The same for the person who bills, with what to do. The client's document never has these requests.
// Reimbursed expenses are not in the service note. ActaZ reads "the amount to be paid" (arts. 14 and 16) and "the gross
// value of the document" (art. 18) as the amount of that note.
pub fn rule_notes(
    rule: Option<PublicRule>,
    (irrf_cents, csll_cents): (i64, i64),
    expense_cents: i64,
) -> Vec<&'static str> {
    let Some(rule) = rule else {
        return Vec::new();
    };
    let mut notes = vec![rule.basis()];
    notes.extend(small_amount_note(rule, irrf_cents + csll_cents));
    if rule != PublicRule::FirmInSimples && expense_cents > 0 {
        notes.push("As despesas ficam fora da NFS-e, e nada é retido sobre elas. Envie os recibos, em nome do órgão, junto com a fatura. Se o órgão pedir uma só nota com tudo, ele retém sobre o valor total.");
    }
    notes
}

fn small_amount_note(rule: PublicRule, federal_cents: i64) -> Option<&'static str> {
    match rule {
        PublicRule::FederalBody if federal_cents <= WAIVED_CENTS => Some(
            "Quando o órgão paga pelo Siafi, ele retém mesmo quando a retenção não passa de R$ 10,00 (art. 135). Um conselho profissional não usa o Siafi e pode dispensar: confirme com ele.",
        ),
        PublicRule::FederalStateCompany if federal_cents == 0 => Some(
            "O valor não passa de R$ 10,00 e por isso a retenção é dispensada (art. 135). Se o órgão pagar por Darf eletrônico no Siafi, ele retém mesmo assim: confirme com ele.",
        ),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn payer(level: &str, agreement: Option<bool>) -> PayerAnswers<'_> {
        PayerAnswers {
            public_body_level: Some(level),
            federal_state_company: None,
            csll_agreement: agreement,
        }
    }

    #[test]
    fn each_payer_withholds_from_ten_thousand_reais_what_its_article_says() {
        use PublicRule::*;
        for (rule, expected) in [
            (FederalBody, (48_000, 10_000)),
            (FederalStateCompany, (48_000, 10_000)),
            (StateOrCity, (48_000, 0)),
            (StateOrCityWithAgreement, (48_000, 10_000)),
            (FirmInSimples, (0, 0)),
        ] {
            assert_eq!(rule.withheld(1_000_000), expected, "{rule:?}");
            assert_eq!(PublicRule::from_code(rule.code()), Some(rule));
        }
    }

    #[test]
    fn only_a_federal_company_waives_the_two_taxes_together_and_a_state_only_the_csll() {
        use PublicRule::*;
        // 8.28 + 1.72 is R$ 10.00, which is waived. One cent more is not, although each tax alone is under the limit.
        assert_eq!(FederalStateCompany.withheld(17_249), (0, 0));
        assert_eq!(FederalStateCompany.withheld(17_250), (828, 173));
        // A federal body pays through Siafi, so it withholds any amount.
        assert_eq!(FederalBody.withheld(15_000), (720, 150));
        assert_eq!(FederalBody.withheld(17_249), (828, 172));
        assert_eq!(StateOrCity.withheld(10_000), (480, 0));
        assert_eq!(StateOrCityWithAgreement.withheld(100_000), (4_800, 0));
        assert_eq!(StateOrCityWithAgreement.withheld(100_050), (4_802, 1_001));
    }

    #[test]
    fn a_missing_answer_is_asked_only_when_it_changes_the_amount() {
        assert_eq!(rule_of(false, PayerAnswers::default(), 1_000_000), Ok(None));
        assert!(rule_of(true, PayerAnswers::default(), 1_000_000).is_err());
        assert!(rule_of(true, payer("0", None), 1_000_000).is_err());
        assert_eq!(
            rule_of(true, payer("1", None), 1_000_000),
            Ok(Some(PublicRule::FederalBody))
        );
        assert!(rule_of(false, payer("3", None), 1_000_000).is_err());
        assert_eq!(
            rule_of(false, payer("3", None), 100_000),
            Ok(Some(PublicRule::StateOrCity))
        );
    }

    #[test]
    fn a_small_fee_of_a_federal_body_says_what_to_confirm() {
        let body = Some(PublicRule::FederalBody);
        // Issued with the waiver: today's amounts do not call it wrong, and both documents give the reason.
        assert_eq!(withheld_now(15_000, body, payer("1", None)), None);
        assert_eq!(withheld_now(17_250, body, payer("1", None)), Some((828, 173)));
        let company = Some(PublicRule::FederalStateCompany);
        assert_eq!(withheld_now(15_000, company, payer("1", None)), Some((720, 150)));
        let said = rule_basis(body, true).unwrap_or_default();
        assert!(said.contains("foi emitida sem retenção"), "{said}");
        for amounts in [(720, 150), (0, 0)] {
            let notes = rule_notes(body, amounts, 0).join(" ");
            assert!(notes.contains("conselho profissional"), "{notes}");
        }
        assert_eq!(rule_notes(body, (48_000, 10_000), 0).len(), 1);
    }

    #[test]
    fn todays_answers_are_compared_by_amount() {
        let (state, private) = (payer("2", None), payer("0", None));
        assert_eq!(withheld_now(1_000_000, None, private), None);
        assert_eq!(withheld_now(1_000_000, None, PayerAnswers::default()), None);
        assert_eq!(withheld_now(1_000_000, None, state), Some((48_000, 0)));
        let agreed = Some(PublicRule::StateOrCityWithAgreement);
        assert_eq!(withheld_now(1_000_000, agreed, state), Some((48_000, 10_000)));
        assert_eq!(withheld_now(1_000_000, agreed, private), Some((15_000, 10_000)));
    }
}
