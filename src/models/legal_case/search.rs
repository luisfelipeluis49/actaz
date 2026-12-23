use laravel::db::Condition;

use crate::models::{Contact, LegalCase};
use crate::support::blind_index::cnj_index;
use crate::support::cnj::CnjNumber;

/// Text search on the plain columns. A sealed case's text is ciphertext, so it matches only through the exact
/// CNJ number's blind index (and its client's name).
pub fn search_condition(firm_id: i64, term: &str) -> laravel::Result<Condition> {
    let matching_clients = Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::name.contains(term))
        .select_column(Contact::id);

    let plain_text =
        LegalCase::title.contains(term) | LegalCase::case_number.contains(term) | LegalCase::subject.contains(term);
    let mut condition = (LegalCase::is_sealed.eq(false) & plain_text) | LegalCase::contact_id.is_in(matching_clients);
    if let Ok(number) = CnjNumber::parse(term) {
        condition |= LegalCase::case_number.eq(number.to_string());
        condition |= LegalCase::case_number_index.eq(cnj_index(firm_id, &number)?);
    }

    Ok(condition)
}
