//! An edit form that was opened before somebody else saved the case (#519).

use crate::models::LegalCase;
use crate::support::validation::field_error;

/// The form field with the `updated_at` that the page was opened with.
const FIELD: &str = "updated_at";

const CHANGED: &str = "Este processo mudou depois que você abriu esta página, e nada foi salvo. O que você digitou continua aqui: abra a versão atual em outra aba, veja o que mudou e faça lá a sua alteração.";

/// Refuses the form when the case changed after the page was opened: saving it would put back the older values of every
/// field. The page always sends the field; a request without it says nothing about what it saw and is not compared.
pub(super) fn ensure_current(legal_case: &LegalCase, opened_with: Option<&str>) -> laravel::Result<()> {
    match opened_with {
        Some(seen) if seen != legal_case.updated_at.to_string() => Err(field_error(FIELD, CHANGED)),
        _ => Ok(()),
    }
}
