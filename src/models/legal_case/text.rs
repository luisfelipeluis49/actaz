use super::*;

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

impl CaseText {
    pub fn stored(self, firm_id: i64, sealed: bool) -> laravel::Result<StoredText> {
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
