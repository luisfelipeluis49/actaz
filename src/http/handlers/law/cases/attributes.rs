use super::*;

/// Validated form values after firm checks and normalization.
pub(super) struct CaseAttributes {
    pub(super) case_type: String,
    /// Title, CNJ number, subject, opposing party and description: encrypted when the case is sealed.
    pub(super) text: CaseText,
    pub(super) status: String,
    pub(super) court: Option<String>,
    pub(super) court_unit: Option<String>,
    pub(super) district: Option<String>,
    pub(super) state: Option<String>,
    pub(super) instance: Option<String>,
    pub(super) phase: Option<String>,
    pub(super) practice_area: Option<String>,
    pub(super) client_polo: Option<String>,
    pub(super) cause_value_cents: Option<i64>,
    pub(super) opened_on: Option<civil::Date>,
    pub(super) closed_on: Option<civil::Date>,
    pub(super) contact_id: Option<i64>,
    pub(super) responsible_user_id: Option<i64>,
}

impl CaseAttributes {
    async fn validate_links(input: &CaseInput, firm_id: i64, current_responsible: Option<i64>) -> laravel::Result<()> {
        let mut errors = InvalidInput::new();
        if let Some(contact_id) = input.contact_id {
            let in_firm = Contact::query()
                .filter(Contact::id.eq(contact_id) & Contact::firm_id.eq(firm_id))
                .exists()
                .await?;
            if !in_firm {
                errors.add("contact_id", "Escolha um cliente cadastrado neste escritório.");
            }
        }
        if let Some(user_id) = input.responsible_user_id
            && Some(user_id) != current_responsible
            && FirmUser::active_in_firm(user_id, firm_id).await?.is_none()
        {
            errors.add("responsible_user_id", "Escolha um responsável ativo neste escritório.");
        }
        if errors.is_empty() { Ok(()) } else { Err(errors.into()) }
    }

    /// `current_responsible` is the case's stored responsible member: keeping it is allowed even if
    /// that member was deactivated since, so unrelated edits don't fail or clear it...
    pub(super) async fn resolve(
        input: CaseInput,
        firm_id: i64,
        current_responsible: Option<i64>,
    ) -> laravel::Result<Self> {
        Self::validate_links(&input, firm_id, current_responsible).await?;
        Ok(Self::from_input(input))
    }

    fn from_input(input: CaseInput) -> Self {
        let judicial = input.case_type == CASE_TYPE_JUDICIAL;
        let judicial_only = |value: Option<String>| if judicial { value } else { None };
        let case_number = input
            .case_number
            .as_deref()
            .and_then(|n| CnjNumber::parse(n).ok())
            .map(|n| n.to_string());
        // The closing date is only what the user entered: closing or archiving never fills it in.
        let closed_on = input.closed_on;

        Self {
            text: CaseText {
                title: input.title,
                case_number: judicial_only(case_number),
                subject: input.subject,
                opposing_party: input.opposing_party,
                description: input.description,
            },
            court: judicial_only(input.court),
            court_unit: judicial_only(input.court_unit),
            district: judicial_only(input.district),
            state: judicial_only(input.state),
            instance: judicial_only(input.instance),
            phase: judicial_only(input.phase),
            case_type: if judicial {
                CASE_TYPE_JUDICIAL.to_string()
            } else {
                CASE_TYPE_EXTRAJUDICIAL.to_string()
            },
            status: input.status,
            practice_area: input.practice_area,
            client_polo: input.client_polo.filter(|s| !s.trim().is_empty()),
            cause_value_cents: input.cause_value.as_deref().and_then(parse_brl_cents),
            opened_on: input.opened_on,
            closed_on,
            contact_id: input.contact_id,
            responsible_user_id: input.responsible_user_id,
        }
    }
}
