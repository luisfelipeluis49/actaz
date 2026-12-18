use super::*;

/// The form values of a new obligation after parsing dates, numbers and ids.
pub(super) struct ParsedObligation {
    pub(super) due_on: civil::Date,
    pub(super) recurrence_kind: String,
    pub(super) interval: Option<i32>,
    pub(super) ends_on: Option<civil::Date>,
    pub(super) lead_days: Vec<i64>,
    pub(super) legal_case_id: Option<i64>,
    pub(super) contact_id: Option<i64>,
    pub(super) vault_document_id: Option<i64>,
    pub(super) responsible_user_id: Option<i64>,
}

impl ParsedObligation {
    pub(super) fn parse(input: &ObligationInput) -> laravel::Result<Self> {
        let lead_text = input
            .lead_days
            .as_deref()
            .filter(|v| !v.is_empty())
            .unwrap_or(crate::models::document_obligation::DEFAULT_LEAD_DAYS);
        Ok(Self {
            due_on: parse_date("due_on", &input.due_on, "Informe a data de vencimento.")?,
            recurrence_kind: input
                .recurrence_kind
                .as_deref()
                .filter(|value| !value.is_empty())
                .unwrap_or(RECURRENCE_NONE)
                .to_string(),
            interval: optional_number("recurrence_interval_days", input.recurrence_interval_days.as_deref())?,
            ends_on: optional_date("recurrence_ends_on", input.recurrence_ends_on.as_deref())?,
            lead_days: parse_lead_days(lead_text).map_err(|message| invalid("lead_days", message))?,
            legal_case_id: optional_id("legal_case_id", input.legal_case_id.as_deref())?,
            contact_id: optional_id("contact_id", input.contact_id.as_deref())?,
            vault_document_id: optional_id("vault_document_id", input.vault_document_id.as_deref())?,
            responsible_user_id: optional_id("responsible_user_id", input.responsible_user_id.as_deref())?,
        })
    }

    pub(super) fn new_obligation<'a>(&'a self, input: &'a ObligationInput) -> NewObligation<'a> {
        NewObligation {
            kind: &input.kind,
            title: input.title.trim(),
            notes: input.notes.as_deref().map(str::trim).filter(|n| !n.is_empty()),
            legal_case_id: self.legal_case_id,
            contact_id: self.contact_id,
            vault_document_id: self.vault_document_id,
            due_on: self.due_on,
            recurrence_kind: &self.recurrence_kind,
            recurrence_interval_days: self.interval,
            recurrence_ends_on: self.ends_on,
            lead_days: &self.lead_days,
            responsible_user_id: self.responsible_user_id,
        }
    }
}

pub(super) fn parse_date(field: &str, value: &str, message: &str) -> laravel::Result<civil::Date> {
    value.trim().parse::<civil::Date>().map_err(|_| invalid(field, message))
}

pub(super) fn optional_date(field: &str, value: Option<&str>) -> laravel::Result<Option<civil::Date>> {
    match value.map(str::trim).filter(|v| !v.is_empty()) {
        None => Ok(None),
        Some(text) => parse_date(field, text, "Informe uma data válida.").map(Some),
    }
}

pub(super) fn optional_id(field: &str, value: Option<&str>) -> laravel::Result<Option<i64>> {
    match value.map(str::trim).filter(|v| !v.is_empty()) {
        None => Ok(None),
        Some(text) => text
            .parse::<i64>()
            .map(Some)
            .map_err(|_| invalid(field, "Selecione uma opção válida.")),
    }
}

pub(super) fn optional_number(field: &str, value: Option<&str>) -> laravel::Result<Option<i32>> {
    match value.map(str::trim).filter(|v| !v.is_empty()) {
        None => Ok(None),
        Some(text) => text
            .parse::<i32>()
            .map(Some)
            .map_err(|_| invalid(field, "Informe um número inteiro.")),
    }
}

pub(super) fn parse_revision(value: &str) -> laravel::Result<i64> {
    value
        .trim()
        .parse::<i64>()
        .map_err(|_| laravel::abort_with(409, "Recarregue a página e tente novamente."))
}
