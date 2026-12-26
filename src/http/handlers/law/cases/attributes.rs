use super::*;

/// Validated form values after firm checks and normalization.
pub(super) struct CaseAttributes {
    pub(super) case_type: String,
    /// Title, CNJ number, subject, opposing party and description: encrypted when the case is sealed.
    /// `None`: no key opens the stored text and nobody typed another one, so it stays as it is (#519).
    pub(super) text: Option<CaseText>,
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

    /// `current` is the stored case on an edit. Keeping its responsible member is allowed even if that member was
    /// deactivated since, so unrelated edits don't fail or clear it.
    pub(super) async fn resolve(
        mut input: CaseInput,
        firm_id: i64,
        current: Option<&LegalCase>,
    ) -> laravel::Result<Self> {
        Self::validate_links(&input, firm_id, current.and_then(|c| c.responsible_user_id)).await?;
        let before = current.map(|c| (c.status.as_str(), c.closed_on));
        input.closed_on = closing_date(&input.status, input.closed_on, before, retention::today()?);
        ensure_closed_after_opened(input.opened_on, input.closed_on)?;
        if input.closed_on != current.and_then(|c| c.closed_on) {
            ensure_not_in_the_future(input.closed_on)?;
        }
        let mut attributes = Self::from_input(input);
        attributes.text = attributes.text.filter(|text| !keeps_stored_text(text, current));
        if let (Some(text), Some(current)) = (&mut attributes.text, current) {
            keep_hidden_subject(text, &attributes.case_type, current);
        }
        if let Some(text) = &attributes.text {
            ensure_whole_text(text, &attributes.case_type, current)?;
        }
        Ok(attributes)
    }

    fn from_input(input: CaseInput) -> Self {
        let judicial = input.case_type == CASE_TYPE_JUDICIAL;
        let judicial_only = |value: Option<String>| if judicial { value } else { None };
        let case_number = input
            .case_number
            .as_deref()
            .and_then(|n| CnjNumber::parse(n).ok())
            .map(|n| n.to_string());

        Self {
            text: Some(CaseText {
                title: input.title.unwrap_or_default(),
                case_number: judicial_only(case_number),
                subject: input.subject,
                opposing_party: input.opposing_party,
                description: input.description,
            }),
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
            closed_on: input.closed_on,
            contact_id: input.contact_id,
            responsible_user_id: input.responsible_user_id,
        }
    }
}

/// The page shows a text that no key opens as empty fields, so saving them empty changes nothing.
fn keeps_stored_text(typed: &CaseText, current: Option<&LegalCase>) -> bool {
    typed.is_blank() && current.is_some_and(LegalCase::has_unreadable_text)
}

/// The form of a judicial case has no field for the subject, except while its text is unreadable. The stored one stays:
/// a save never removes what its form does not show (#519).
fn keep_hidden_subject(typed: &mut CaseText, case_type: &str, current: &LegalCase) {
    if case_type != CASE_TYPE_JUDICIAL || typed.subject.is_some() {
        return;
    }
    if let Ok(stored) = current.real_text() {
        typed.subject = stored.subject;
    }
}

/// What was typed replaces the whole text, also one that cannot be read. The number is asked for when the case had one:
/// without it, its index would go and nobody would find the case or its publications by the number.
fn ensure_whole_text(text: &CaseText, case_type: &str, current: Option<&LegalCase>) -> laravel::Result<()> {
    let mut errors = InvalidInput::new();
    if text.title.trim().is_empty() || is_placeholder(&text.title) {
        errors.add("title", "Informe o título do caso.");
    }
    let judicial = case_type == CASE_TYPE_JUDICIAL;
    if !judicial && text.subject.as_deref().is_none_or(|subject| subject.trim().is_empty()) {
        errors.add("subject", SUBJECT_MISSING);
    }
    let lost_number = current.is_some_and(|c| c.has_unreadable_text() && c.case_number_index.is_some());
    if judicial && lost_number && text.case_number.is_none() {
        errors.add(
            "case_number",
            "O número guardado também está ilegível. Digite o número do processo para substituir o texto.",
        );
    }
    if errors.is_empty() { Ok(()) } else { Err(errors.into()) }
}

/// The closing date to store (#519). The 5 years of retention start on it, so a case that ends always gets one:
/// today, unless the person chose another day. An open case has none. A date left from an earlier closing does not
/// count for a new one, because it would end the retention too early. An old closed case without a date stays
/// without it, because today would be wrong for it; the list of these cases asks for it.
fn closing_date(
    status: &str,
    typed: Option<civil::Date>,
    before: Option<(&str, Option<civil::Date>)>,
    today: civil::Date,
) -> Option<civil::Date> {
    let ended = |status: &str| retention::FINAL_STATUSES.contains(&status);
    if !ended(status) {
        return None;
    }
    let was_ended = before.is_some_and(|(status, _)| ended(status));
    if was_ended {
        return typed;
    }
    let left_over = before.and_then(|(_, closed_on)| closed_on);
    typed.filter(|date| left_over != Some(*date)).or(Some(today))
}

pub(super) fn ensure_closed_after_opened(
    opened: Option<civil::Date>,
    closed: Option<civil::Date>,
) -> laravel::Result<()> {
    if let (Some(opened), Some(closed)) = (opened, closed)
        && closed < opened
    {
        let mut errors = InvalidInput::new();
        errors.add("closed_on", CLOSED_BEFORE_OPENED);
        return Err(errors.into());
    }
    Ok(())
}

/// The retention would start late and the data would stay longer than the law allows.
pub(super) fn ensure_not_in_the_future(closed: Option<civil::Date>) -> laravel::Result<()> {
    let today = retention::today()?;
    if closed.is_some_and(|closed| closed > today) {
        let mut errors = InvalidInput::new();
        errors.add("closed_on", "A data de encerramento não pode ser no futuro.");
        return Err(errors.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use laravel::time::civil::date;

    const TODAY: civil::Date = date(2026, 12, 25);

    #[test]
    fn a_case_that_ends_gets_today_or_the_day_the_person_chose() {
        let chosen = date(2026, 11, 3);
        for status in ["closed", "archived"] {
            assert_eq!(closing_date(status, None, None, TODAY), Some(TODAY));
            assert_eq!(closing_date(status, None, Some(("active", None)), TODAY), Some(TODAY));
            assert_eq!(
                closing_date(status, Some(chosen), Some(("active", None)), TODAY),
                Some(chosen)
            );
        }
    }

    #[test]
    fn a_reopened_case_loses_its_date_and_an_old_one_does_not_count_again() {
        let old = date(2020, 1, 10);
        assert_eq!(
            closing_date("active", Some(old), Some(("closed", Some(old))), TODAY),
            None
        );
        assert_eq!(
            closing_date("closed", Some(old), Some(("active", Some(old))), TODAY),
            Some(TODAY)
        );
    }

    #[test]
    fn editing_a_closed_case_keeps_what_the_form_says() {
        let old = date(2020, 1, 10);
        assert_eq!(closing_date("closed", None, Some(("closed", None)), TODAY), None);
        assert_eq!(
            closing_date("archived", Some(old), Some(("closed", Some(old))), TODAY),
            Some(old)
        );
    }
}
