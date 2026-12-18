//! APP_KEY rotation for the Domicílio's encrypted columns (#82; ADR 0014 "Key handling and rotation"). Called by
//! `sealed:rotate-keys`: re-encrypts values still under a previous key and recomputes the CNJ blind index.

use laravel::model::update;
use laravel::stream::TryStreamExt;

use crate::models::domicilio::{
    DomicilioCommunication, DomicilioCredential, DomicilioOpening, DomicilioRepresentative,
};
use crate::services::retention::with_erasure;
use crate::support::blind_index::cnj_index;
use crate::support::cnj::CnjNumber;

/// Rows rewritten.
pub async fn rotate() -> laravel::Result<u64> {
    let mut count = rotate_representatives().await?;
    count += rotate_credentials().await?;
    count += rotate_communications().await?;
    count += rotate_openings().await?;
    Ok(count)
}

async fn rotate_representatives() -> laravel::Result<u64> {
    let mut count = 0;
    let mut representatives = DomicilioRepresentative::query().lazy_by_id(100);
    while let Some(mut representative) = representatives.try_next().await? {
        if representative.cpf.uses_previous_key() {
            let cpf = representative.cpf.as_str().to_string();
            update!(representative { cpf: cpf }).await?;
            count += 1;
        }
    }
    Ok(count)
}

async fn rotate_credentials() -> laravel::Result<u64> {
    let mut count = 0;
    let mut credentials = DomicilioCredential::query().lazy_by_id(100);
    while let Some(mut credential) = credentials.try_next().await? {
        if credential.secret.uses_previous_key() {
            let secret = (*credential.secret).clone();
            update!(credential { secret: secret }).await?;
            count += 1;
        }
    }
    Ok(count)
}

async fn rotate_communications() -> laravel::Result<u64> {
    let mut count = 0;
    let mut communications = DomicilioCommunication::query().lazy_by_id(100);
    while let Some(mut communication) = communications.try_next().await? {
        let process = communication.process_number();
        let index = match CnjNumber::parse(&process) {
            Ok(number) => Some(cnj_index(communication.firm_id, &number)?),
            Err(_) => None,
        };
        let content = communication.opened_content();
        update!(communication {
            source_process: process,
            case_number_index: index,
            content: content,
        })
        .await?;
        count += 1;
    }
    Ok(count)
}

/// The opening log is append-only; the trigger lets only the CPF change, and only inside this transaction.
async fn rotate_openings() -> laravel::Result<u64> {
    let stale: Vec<DomicilioOpening> = DomicilioOpening::query()
        .get()
        .await?
        .into_iter()
        .filter(|o| o.cpf.as_ref().is_some_and(|cpf| cpf.uses_previous_key()))
        .collect();
    with_erasure(async || {
        let mut rewritten = 0;
        for mut opening in stale {
            let cpf = opening.cpf.as_ref().map(|cpf| cpf.as_str().to_string());
            update!(opening { cpf: cpf }).await?;
            rewritten += 1;
        }
        Ok(rewritten)
    })
    .await
}
