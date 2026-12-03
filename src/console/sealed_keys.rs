use laravel::console::{Console, command};
use laravel::model::update;
use laravel::stream::TryStreamExt;

use crate::models::{CourtCredential, LegalCase};

/// After an APP_KEY rotation (ADR 0014): re-encrypt sealed case text and court credentials still under a key in
/// APP_PREVIOUS_KEYS, and recompute every CNJ blind index with the new key.
#[command("sealed:rotate-keys")]
pub async fn rotate_keys(console: &mut Console) -> laravel::Result<()> {
    let mut cases = LegalCase::query().lazy_by_id(100);
    let mut case_count = 0;
    while let Some(mut legal_case) = cases.try_next().await? {
        let text = legal_case.text();
        if text.case_number.is_none() && !legal_case.is_sealed {
            continue;
        }
        let sealed = legal_case.is_sealed;
        legal_case.write_text(text, sealed).await?;
        case_count += 1;
    }

    let mut credentials = CourtCredential::query().lazy_by_id(100);
    let mut credential_count = 0;
    while let Some(mut credential) = credentials.try_next().await? {
        let stale = credential.login.uses_previous_key()
            || credential.password.uses_previous_key()
            || credential.notes.as_ref().is_some_and(|n| n.uses_previous_key());
        if !stale {
            continue;
        }
        let login = credential.login.as_str().to_string();
        let password = credential.password.as_str().to_string();
        let notes = credential.notes.as_deref().cloned();
        update!(credential {
            login: login,
            password: password,
            notes: notes,
        })
        .await?;
        credential_count += 1;
    }

    // Domicílio Judicial Eletrônico (#82): CPFs, API credentials, process numbers (and their index), opened content.
    let domicilio_count = crate::services::domicilio::keys::rotate().await?;

    console.success(format!(
        "{case_count} processos reindexados/recriptografados, {credential_count} credenciais recriptografadas e \
         {domicilio_count} registros do Domicílio atualizados."
    ));
    Ok(())
}
