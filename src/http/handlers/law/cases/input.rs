use super::*;

/// `?oportunidade=` on the form of a new case: the won opportunity that becomes the case.
#[laravel::query]
pub struct NewCaseQuery {
    pub oportunidade: Option<i64>,
    /// `?cliente=`: the client whose page the person comes from (#519).
    pub cliente: Option<i64>,
}

#[laravel::query]
#[derive(Serialize)]
pub struct CaseFilters {
    #[default]
    #[validate(max_length(100))]
    pub q: String,
    #[validate(one_of(["active", "suspended", "closed", "archived"]))]
    pub status: Option<String>,
    #[validate(one_of(["judicial", "extrajudicial"]))]
    pub case_type: Option<String>,
    #[validate(max_length(64))]
    pub practice_area: Option<String>,
    #[validate(one_of(["ativo", "passivo", "terceiro"]))]
    pub client_polo: Option<String>,
    pub responsible_user_id: Option<i64>,
    #[default = 1]
    #[validate(min_value(1))]
    pub page: u32,
}

/// Create/edit form. Judicial-only fields are dropped server-side for extrajudicial matters.
#[laravel::input]
pub struct CaseInput {
    #[validate(
        required.message("Escolha o tipo do caso."),
        one_of(["judicial", "extrajudicial"]).message("Escolha um tipo de caso válido.")
    )]
    pub case_type: String,
    #[validate(
        required_unless(keeps_unreadable_text, true).message("Informe o título do caso."),
        max_length(255).message("Use no máximo :max caracteres.")
    )]
    pub title: Option<String>,
    #[validate(
        required.message("Escolha a situação do caso."),
        one_of(["active", "suspended", "closed", "archived"]).message("Escolha uma situação válida.")
    )]
    pub status: String,
    #[validate(max_length(30).message("Use no máximo :max caracteres."), CnjNumberRule)]
    pub case_number: Option<String>,
    #[validate(max_length(255).message("Use no máximo :max caracteres."))]
    pub court: Option<String>,
    #[validate(max_length(255).message("Use no máximo :max caracteres."))]
    pub court_unit: Option<String>,
    #[validate(max_length(255).message("Use no máximo :max caracteres."))]
    pub district: Option<String>,
    #[transform(uppercase)]
    #[validate(one_of([
        "AC", "AL", "AP", "AM", "BA", "CE", "DF", "ES", "GO", "MA", "MT", "MS", "MG", "PA", "PB", "PR", "PE", "PI", "RJ",
        "RN", "RS", "RO", "RR", "SC", "SP", "SE", "TO"
    ])
    .message("Escolha uma UF válida."))]
    pub state: Option<String>,
    #[validate(one_of(["first", "second", "superior"]).message("Escolha uma instância válida."))]
    pub instance: Option<String>,
    #[validate(one_of(["knowledge", "appeal", "enforcement", "closed"]).message("Escolha uma fase válida."))]
    pub phase: Option<String>,
    #[validate(PracticeAreaRule)]
    pub practice_area: Option<String>,
    #[validate(one_of(["ativo", "passivo", "terceiro"]).message("Escolha um polo válido."))]
    pub client_polo: Option<String>,
    #[validate(ExtrajudicialSubjectRule, max_length(255).message("Use no máximo :max caracteres."))]
    pub subject: Option<String>,
    #[validate(max_length(255).message("Use no máximo :max caracteres."))]
    pub opposing_party: Option<String>,
    #[validate(BrlAmountRule)]
    pub cause_value: Option<String>,
    #[validate(date.message("Informe uma data válida."))]
    pub opened_on: Option<civil::Date>,
    #[validate(date.message("Informe uma data válida."), ClosedOnRule)]
    pub closed_on: Option<civil::Date>,
    #[validate(max_length(10000).message("Use no máximo :max caracteres."))]
    pub description: Option<String>,
    pub contact_id: Option<i64>,
    pub responsible_user_id: Option<i64>,
    /// Segredo de justiça (#28). Honoured only for `law.cases.sealed.manage`; others keep the stored value.
    #[serde(default)]
    pub is_sealed: bool,
    #[validate(one_of(["normal", "confidencial", "sigiloso"]))]
    pub confidentiality_level: Option<String>,
    /// The team of a new confidential case (#519). Ignored on an edit: the case page changes the team.
    #[serde(default)]
    pub member_ids: Vec<i64>,
    /// Another case of the firm has the same CNJ number, and that is right: an appeal or an incident (#519).
    #[serde(default)]
    pub confirm_same_number: bool,
    /// The edit page showed that no key opens the text of the case, so its fields are empty (#519). It only lets them
    /// pass here: `CaseAttributes::resolve` looks at the stored case before it accepts an empty text.
    #[serde(default)]
    pub keeps_unreadable_text: bool,
    /// The case's `updated_at` when the edit page was opened, so that an old tab does not overwrite newer values.
    #[validate(max_length(64))]
    pub updated_at: Option<String>,
}

impl ValidatesRequest for CaseInput {
    /// Only members who may manage cases get validation feedback; the handlers re-check the policy...
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        let Some(user) = request.user::<User>().await? else {
            return Ok(false);
        };
        let Some(membership) = FirmUser::active_for_user(user.id).await? else {
            return Ok(false);
        };

        Ok(LegalCasePolicy::create(&user, membership.firm_id).await)
    }
}

/// CNJ unique number with Res. CNJ 65/2008 Anexo VIII check digits.
pub(super) struct CnjNumberRule;

impl ValidationRule for CnjNumberRule {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        let Some(value) = field.value.and_then(|v| v.as_str()) else {
            return Ok(());
        };

        match CnjNumber::parse(value) {
            Ok(_) => Ok(()),
            Err(CnjError::Format) => Err(field.reject("Informe o número CNJ no formato NNNNNNN-DD.AAAA.J.TR.OOOO.")),
            Err(CnjError::CheckDigits) => {
                Err(field
                    .reject("Número CNJ inválido: o dígito verificador não confere (Res. CNJ 65/2008, Anexo VIII)."))
            }
        }
    }
}

pub(super) const SUBJECT_MISSING: &str = "Informe o assunto do caso extrajudicial.";

/// An extrajudicial case has no number, so it needs a subject.
pub(super) struct ExtrajudicialSubjectRule;

impl ValidationRule for ExtrajudicialSubjectRule {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        let typed = field
            .value
            .and_then(|v| v.as_str())
            .is_some_and(|text| !text.trim().is_empty());
        let extrajudicial = field.get("case_type").and_then(|v| v.as_str()) == Some(CASE_TYPE_EXTRAJUDICIAL);
        // `true` from JSON, `1` from the hidden field of the form.
        let kept = field
            .get("keeps_unreadable_text")
            .is_some_and(|v| v.as_bool() == Some(true) || matches!(v.as_str(), Some("1" | "true")));
        if extrajudicial && !typed && !kept {
            return Err(field.reject(SUBJECT_MISSING));
        }
        Ok(())
    }

    /// It checks a missing and an empty field too.
    fn implicit(&self) -> bool {
        true
    }
}

pub(super) struct PracticeAreaRule;

impl ValidationRule for PracticeAreaRule {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        match field.value.and_then(|v| v.as_str()) {
            Some(slug) if !is_practice_area(slug) => Err(field.reject("Escolha uma área de atuação válida.")),
            _ => Ok(()),
        }
    }
}

pub(in crate::http::handlers::law) struct BrlAmountRule;

impl ValidationRule for BrlAmountRule {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        match field.value.and_then(|v| v.as_str()) {
            Some(amount) if parse_brl_cents(amount).is_none() => {
                Err(field.reject("Informe o valor em reais, por exemplo 1.234,56."))
            }
            _ => Ok(()),
        }
    }
}

pub(super) const CLOSED_BEFORE_OPENED: &str = "A data de encerramento deve ser igual ou posterior à data de abertura.";

/// `closed_on` may not precede `opened_on`; skipped when either date is blank.
pub(super) struct ClosedOnRule;

impl ValidationRule for ClosedOnRule {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        let closed = field
            .value
            .and_then(|v| v.as_str())
            .and_then(|s| s.parse::<civil::Date>().ok());
        let opened = field
            .get("opened_on")
            .and_then(|v| v.as_str())
            .and_then(|s| s.parse::<civil::Date>().ok());

        match (opened, closed) {
            (Some(opened), Some(closed)) if closed < opened => Err(field.reject(CLOSED_BEFORE_OPENED)),
            _ => Ok(()),
        }
    }
}
