use super::*;
use crate::support::lenient_encrypted::{PLACEHOLDER_REFUSED, UNREADABLE_TEXT, Unreadable, is_placeholder};

/// Why an act that needs the title or the number of the case is refused (#519).
pub const UNREADABLE_CASE: &str = "Não foi possível ler o texto deste processo (título, número e partes), e esta ação precisa dele. Fale com o suporte.";

/// The free-text fields of a case that are encrypted at rest when it is sealed (ADR 0014).
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize, db::Json)]
pub struct CaseText {
    pub title: String,
    pub case_number: Option<String>,
    pub subject: Option<String>,
    pub opposing_party: Option<String>,
    pub description: Option<String>,
}

impl fmt::Debug for CaseText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CaseText([redacted])")
    }
}

/// Column values for writing a [`CaseText`]: plain for an ordinary case, placeholder plus ciphertext when sealed.
pub struct StoredText {
    pub title: String,
    pub case_number: Option<String>,
    pub subject: Option<String>,
    pub opposing_party: Option<String>,
    pub description: Option<String>,
    pub sealed_text: Option<CaseText>,
    pub case_number_index: Option<String>,
}

impl LegalCase {
    /// The case's text for a page: decrypted for a sealed case, the plain columns otherwise. When no key opens it, the
    /// title says so and the rest is empty (#519). Anything that leaves the page, is stored or is computed from the
    /// text uses [`LegalCase::real_text`] or [`LegalCase::text_for_act`].
    /// Only call it on a case the user may see (see [`LegalCase::visible_to`]).
    pub fn text(&self) -> CaseText {
        self.real_text().unwrap_or_else(|_| CaseText {
            title: UNREADABLE_TEXT.to_string(),
            ..CaseText::default()
        })
    }

    /// The case's text, or the fault that no key opens it.
    pub fn real_text(&self) -> Result<CaseText, Unreadable> {
        if self.is_sealed
            && let Some(sealed) = self.sealed_text.read("legal_cases", self.id)?
        {
            return Ok(sealed.clone());
        }
        Ok(CaseText {
            title: self.title.clone(),
            case_number: self.case_number.clone(),
            subject: self.subject.clone(),
            opposing_party: self.opposing_party.clone(),
            description: self.description.clone(),
        })
    }

    /// The case's text for an act that cannot go on without it.
    pub fn text_for_act(&self) -> laravel::Result<CaseText> {
        self.real_text().map_err(|_| laravel::abort_with(422, UNREADABLE_CASE))
    }

    pub fn has_unreadable_text(&self) -> bool {
        self.is_sealed && self.sealed_text.is_unreadable()
    }
}

impl CaseText {
    /// Whether nothing was typed into any of the fields.
    pub fn is_blank(&self) -> bool {
        let fields = [
            &self.case_number,
            &self.subject,
            &self.opposing_party,
            &self.description,
        ];
        self.title.trim().is_empty() && fields.into_iter().flatten().all(|text| text.trim().is_empty())
    }

    pub fn stored(self, firm_id: i64, sealed: bool) -> laravel::Result<StoredText> {
        if is_placeholder(&self.title) {
            return Err(laravel::Error::msg(PLACEHOLDER_REFUSED));
        }
        let case_number_index = match self.case_number.as_deref().map(CnjNumber::parse) {
            Some(Ok(number)) => Some(cnj_index(firm_id, &number)?),
            _ => None,
        };

        if !sealed {
            return Ok(StoredText {
                title: self.title,
                case_number: self.case_number,
                subject: self.subject,
                opposing_party: self.opposing_party,
                description: self.description,
                sealed_text: None,
                case_number_index,
            });
        }

        Ok(StoredText {
            title: SEALED_TITLE.to_string(),
            case_number: None,
            subject: None,
            opposing_party: None,
            description: None,
            sealed_text: Some(self),
            case_number_index,
        })
    }
}
