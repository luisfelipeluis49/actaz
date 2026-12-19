use laravel::db;
use serde::{Deserialize, Serialize};

use crate::models::seccional_fee_minimum::SeccionalFeeMinimum;
use crate::services::crm_funnel::field_error;
use crate::support::fees::{Assessment, FeeInput};
use crate::support::oab::is_oab_section;

use super::{DEFAULT_VALIDITY, MAX_VALIDITY, REQUIRED_TERMS};

#[derive(Clone, Debug, Deserialize, Serialize, laravel::validation::Validate)]
#[serde(default, deny_unknown_fields)]
pub struct ProposalTerms {
    pub fee: FeeInput,
    pub object: String,
    pub scope: Option<Scope>,
    pub instance: String,
    pub payment: String,
    pub expenses_included: Option<bool>,
    pub court_costs_included: Option<bool>,
    pub settlement: String,
    pub sucumbencia: String,
    pub adjustment_termination: String,
    pub validity_days: Option<u16>,
    pub service_uf: Option<String>,
    pub minimum_id: Option<i64>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, laravel::prelude::Enum)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    All,
    Specific,
}

impl Default for ProposalTerms {
    fn default() -> Self {
        Self {
            fee: FeeInput::default(),
            object: String::new(),
            scope: None,
            instance: String::new(),
            payment: String::new(),
            expenses_included: None,
            court_costs_included: None,
            settlement: String::new(),
            sucumbencia: "Os honorários de sucumbência pertencem ao advogado, salvo ajuste expresso em contrário."
                .into(),
            adjustment_termination: String::new(),
            validity_days: Some(DEFAULT_VALIDITY),
            service_uf: None,
            minimum_id: None,
        }
    }
}

impl ProposalTerms {
    pub fn validate_size(&self) -> laravel::Result<()> {
        if [
            &self.object,
            &self.instance,
            &self.payment,
            &self.settlement,
            &self.sucumbencia,
            &self.adjustment_termination,
        ]
        .into_iter()
        .any(|text| text.chars().count() > 4000)
        {
            return Err(field_error("terms", "Use até 4.000 caracteres por cláusula."));
        }
        if self.service_uf.as_deref().is_some_and(|uf| !is_oab_section(uf)) {
            return Err(field_error("terms", "Selecione uma UF válida."));
        }
        Ok(())
    }

    pub(super) fn check_required(&self, parties: &Parties, assessment: &mut Assessment) {
        for (missing, code, message) in [
            (
                parties.client.trim().is_empty(),
                "client",
                "Informe o nome do cliente no cadastro do contato.",
            ),
            (
                parties.oab.is_none(),
                "oab",
                "Cadastre a inscrição ativa na OAB do advogado responsável.",
            ),
            (
                self.object.trim().is_empty(),
                "object",
                "Descreva o objeto da proposta.",
            ),
            (
                self.scope.is_none() || matches!(self.scope, Some(Scope::Specific)) && self.instance.trim().is_empty(),
                "scope",
                "Informe o alcance do patrocínio e, quando limitada, a instância.",
            ),
        ] {
            if missing {
                assessment.block(code, message, REQUIRED_TERMS);
            }
        }
        self.check_payment_terms(assessment);
    }

    fn check_payment_terms(&self, assessment: &mut Assessment) {
        for (missing, code, message) in [
            (
                self.payment.trim().is_empty(),
                "payment",
                "Informe as condições de pagamento.",
            ),
            (
                self.expenses_included.is_none(),
                "expenses",
                "Indique se as despesas estão incluídas.",
            ),
            (
                self.court_costs_included.is_none(),
                "court_costs",
                "Indique se as custas judiciais estão incluídas.",
            ),
            (
                self.settlement.trim().is_empty(),
                "settlement",
                "Descreva o efeito de um acordo sobre os honorários.",
            ),
            (
                self.sucumbencia.trim().is_empty(),
                "sucumbencia",
                "Preencha a cláusula de sucumbência.",
            ),
            (
                self.adjustment_termination.trim().is_empty(),
                "adjustment_termination",
                "Preencha a cláusula de reajuste e rescisão.",
            ),
        ] {
            if missing {
                assessment.block(code, message, REQUIRED_TERMS);
            }
        }
        self.check_validity(assessment);
    }

    fn check_validity(&self, assessment: &mut Assessment) {
        if !self
            .validity_days
            .is_some_and(|days| (1..=MAX_VALIDITY).contains(&days))
        {
            assessment.block(
                "validity_days",
                "Informe a validade entre 1 e 3.650 dias corridos.",
                "CC, arts. 132, 427 e 428",
            );
        }
    }
}

#[derive(db::FromRow, Serialize)]
pub struct Parties {
    pub client: String,
    pub firm: String,
    pub lawyer: Option<String>,
    pub oab: Option<String>,
}

#[derive(Serialize)]
pub struct Review {
    pub parties: Parties,
    pub assessment: Assessment,
    pub minimum: Option<SeccionalFeeMinimum>,
    pub service_uf: Option<String>,
}
