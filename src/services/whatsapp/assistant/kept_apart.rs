//! Released cases that the assistant may not speak about, `confidencial` ones by the rule `LegalCase::told_on_whatsapp`
//! (#519, ADR 0060), and the fixed text that shows their client the way to the portal and to a person.

use crate::config::public_address::firm_origin;
use crate::models::{Firm, LegalCase, PortalAccess};
use crate::services::agent_runtime::PortalVisibleCase;

/// The word that the fixed text offers. It works without the model, which does not know that it was offered.
const PERSON_KEYWORD: &str = "ATENDENTE";

/// What the assistant may speak about at this moment. Read again after the model has answered: a level may have changed.
pub(super) struct Scope {
    told: Vec<i64>,
    /// The client can open a case in the portal that is not told here. Never which, nor how many.
    pub(super) keeps_cases_apart: bool,
}

impl Scope {
    pub(super) async fn read(firm_id: i64, contact_id: i64) -> laravel::Result<Self> {
        let access = PortalAccess::find_for_contact(firm_id, contact_id).await?;
        if !access.is_some_and(|access| access.is_login_allowed()) {
            return Ok(Self {
                told: Vec::new(),
                keeps_cases_apart: false,
            });
        }
        let released = LegalCase::query()
            .filter(LegalCase::released_to_client(firm_id, contact_id))
            .get()
            .await?;
        let (told, apart): (Vec<_>, Vec<_>) = released.into_iter().partition(LegalCase::may_be_told_on_whatsapp);
        Ok(Self {
            told: told.into_iter().map(|legal_case| legal_case.id).collect(),
            keeps_cases_apart: !apart.is_empty(),
        })
    }

    /// The answer that the model built from `cases`, or nothing when one of them may not be told any more, or when the
    /// model was told of no case: it would then say that the client has none.
    pub(super) fn allowed(&self, cases: &[PortalVisibleCase], answer: String) -> String {
        let still_told = cases.iter().all(|case| self.told.contains(&case.id));
        if !still_told || (cases.is_empty() && self.keeps_cases_apart) {
            return String::new();
        }
        answer
    }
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
