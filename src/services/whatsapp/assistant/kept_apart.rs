//! Released cases that the assistant may not speak about, like `confidencial` ones (`agent_runtime::whatsapp_scope`,
//! #519, ADR 0060), and the fixed text that shows their client the way to the portal and to a person.

use crate::config::public_address::firm_origin;
use crate::models::Firm;
use crate::services::agent_runtime::{PortalVisibleCase, WhatsappScope};

/// The word that the fixed text offers. It works without the model, which does not know that it was offered.
const PERSON_KEYWORD: &str = "ATENDENTE";

/// The answer that the model built from `cases`, or nothing when one of them may not be told any more, or when the model
/// was told of no case: it would then say that the client has none.
pub(super) fn allowed_answer(scope: &WhatsappScope, cases: &[PortalVisibleCase], answer: String) -> String {
    let still_told = cases.iter().all(|case| scope.told.contains(&case.id));
    if !still_told || (cases.is_empty() && scope.keeps_cases_apart) {
        return String::new();
    }
    answer
}

/// The whole message is the word of the fixed text.
pub(super) fn asks_for_a_person(text: &str) -> bool {
    text.trim_matches(|c: char| !c.is_alphanumeric())
        .eq_ignore_ascii_case(PERSON_KEYWORD)
}

/// Says neither which cases nor how many. `person_called`: the conversation already waits for a person.
pub(super) fn portal_note(firm: &Firm, person_called: bool) -> String {
    let origin = firm_origin(&laravel::config().app, firm.domain.as_deref());
    let person = if person_called {
        "Já avisamos a equipe: uma pessoa vai responder por aqui.".to_string()
    } else {
        format!("Para falar com uma pessoa da equipe por aqui, responda {PERSON_KEYWORD}.")
    };
    format!(
        "Para proteger suas informações, nem tudo pode ser tratado pelo WhatsApp. Consulte os detalhes no Portal do \
         Cliente: {origin}/portal/entrar ou fale com o escritório. {person}"
    )
}
