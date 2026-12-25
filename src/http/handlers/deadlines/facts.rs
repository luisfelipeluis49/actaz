//! The facts of a deadline as the forms send them, and the engine request they make ("Novo prazo" and a correction).

use laravel::time::civil;
use laravel::validation::InvalidInput;

use crate::models::LegalCase;
use crate::models::case_court::court_of_form;
use crate::support::deadlines::{
    AlternateTrigger, CourtRef, DeadlineKind, DeadlineRequest, DoubledReason, LengthUnit, RecessRule, STF_SEGMENT,
    SubstantiveNature, TriggerKind,
};

#[laravel::input]
#[validate(authenticated)]
pub struct StoreDeadlineInput {
    #[validate(required.message("Selecione o processo."))]
    pub legal_case_id: i64,
    #[validate(
        required.message("Informe o título do prazo."),
        max_length(255).message("Use no máximo :max caracteres.")
    )]
    pub title: String,
    #[validate(required.message("Selecione o tipo de prazo."))]
    pub kind: DeadlineKind,
    #[validate(required.message("Selecione o marco inicial."))]
    pub trigger_kind: TriggerKind,
    #[validate(required.message("Informe a data do marco inicial."))]
    pub trigger_date: civil::Date,
    #[validate(
        required.message("Informe a duração do prazo."),
        min_value(1).message("A duração deve ser de pelo menos 1."),
        max_value(3650).message("A duração deve ser de no máximo 3650.")
    )]
    pub length: u32,
    #[validate(required.message("Selecione a unidade."))]
    pub unit: LengthUnit,
    pub doubled_reason: Option<DoubledReason>,
    /// Substantive deadlines only (#98): judicial (filing a case) or extrajudicial. Empty means judicial.
    pub substantive_nature: Option<SubstantiveNature>,
    /// The portal intimation of the same act (#103, F3): both or neither.
    pub alternate_trigger_kind: Option<TriggerKind>,
    pub alternate_trigger_date: Option<civil::Date>,
    /// Where the case runs (`J.TR/unit`), asked once and kept on the case (#519).
    #[validate(max_length(40).message("Use no máximo :max caracteres."))]
    pub case_place: Option<String>,
    /// Criminal deadlines only (#519): whether an exception of CPP Art. 798-A applies.
    pub recess_rule: Option<RecessRule>,
    /// STF only (#104, H2): the party has the prerogative of personal intimation (Res. STF 700/2020, art. 3º).
    pub personal_intimation: Option<bool>,
    pub assignee_id: Option<i64>,
    /// Put the responsible person on the case's team in the same step (#519).
    #[serde(default)]
    pub add_to_team: bool,
    #[validate(max_length(40).message("Use no máximo :max caracteres."))]
    pub court_ref: Option<String>,
    #[validate(
        required.message("Informe a antecedência do prazo interno."),
        min_value(0).message("A antecedência não pode ser negativa."),
        max_value(30).message("A antecedência deve ser de no máximo 30 dias úteis.")
    )]
    pub soft_offset_days: u32,
}

/// Builds the engine request, validating the optional court reference (`J.TR`).
pub async fn deadline_request(input: &StoreDeadlineInput, legal_case: &LegalCase) -> laravel::Result<DeadlineRequest> {
    let explicit_court = input.court_ref.as_deref().map(str::trim).filter(|s| !s.is_empty());
    if let Some(code) = explicit_court
        && CourtRef::parse(code).is_none()
    {
        let mut errors = InvalidInput::new();
        errors.add(
            "court_ref",
            "Informe o tribunal no formato J.TR do número CNJ (ex.: 8.26 para o TJSP).",
        );
        return Err(errors.into());
    }

    let alternate_trigger = alternate_trigger(input.alternate_trigger_kind, input.alternate_trigger_date)
        .map_err(|(field, message)| field_invalid(field, message))?;
    let court = court_of_form(explicit_court, input.case_place.as_deref(), legal_case).await??;
    if let Some(message) = stf_channel_error(
        &court,
        input.trigger_kind,
        alternate_trigger,
        input.personal_intimation.unwrap_or(false),
    ) {
        return Err(field_invalid("trigger_kind", message));
    }

    Ok(DeadlineRequest {
        kind: input.kind,
        trigger_kind: input.trigger_kind,
        trigger_date: input.trigger_date,
        length: input.length,
        unit: input.unit,
        doubled_reason: input.doubled_reason,
        substantive_nature: (input.kind == DeadlineKind::Substantive)
            .then(|| input.substantive_nature.unwrap_or_default()),
        court,
        soft_offset_days: input.soft_offset_days,
        alternate_trigger,
        recess: input.recess_rule.filter(|_| input.kind == DeadlineKind::Criminal),
    })
}

fn field_invalid(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field, message.to_string());
    errors.into()
}

/// The portal intimation of the same act (#103, F3) from the form: both fields or neither.
pub fn alternate_trigger(
    kind: Option<TriggerKind>,
    date: Option<civil::Date>,
) -> Result<Option<AlternateTrigger>, (&'static str, &'static str)> {
    match (kind, date) {
        (None, None) => Ok(None),
        (Some(kind), Some(date)) if kind.is_portal() || kind == TriggerKind::Manual => {
            Ok(Some(AlternateTrigger { kind, date }))
        }
        (Some(_), Some(_)) => Err((
            "alternate_trigger_kind",
            "Escolha uma intimação pelo portal: consulta, intimação tácita ou citação eletrônica confirmada.",
        )),
        (Some(_), None) => Err(("alternate_trigger_date", "Informe a data da intimação pelo portal.")),
        (None, Some(_)) => Err(("alternate_trigger_kind", "Escolha o tipo da intimação pelo portal.")),
    }
}

/// #104, H2 (Res. STF 700/2020, art. 3º §§1º–2º): at the STF a private party's deadline runs from the DJe
/// publication; electronic intimation and tacit ciência are only for a party with the prerogative of personal
/// intimation, which the user must state.
pub fn stf_channel_error(
    court: &CourtRef,
    trigger_kind: TriggerKind,
    alternate: Option<AlternateTrigger>,
    personal_intimation: bool,
) -> Option<&'static str> {
    let portal = trigger_kind.is_portal() || alternate.is_some();
    (court.segment == Some(STF_SEGMENT) && portal && !personal_intimation).then_some(
        "No STF, o prazo do advogado particular corre da publicação no DJe (Res. STF 700/2020, art. 3º). Para usar \
         intimação eletrônica ou ciência tácita, indique que a parte tem prerrogativa de intimação pessoal.",
    )
}
