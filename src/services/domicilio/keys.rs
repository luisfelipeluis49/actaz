//! APP_KEY rotation for the Domicílio's encrypted columns (#82; ADR 0014 "Key handling and rotation"). Called by
//! `sealed:rotate-keys`: re-encrypts values still under a previous key and recomputes the CNJ blind index.

use laravel::crypt;
use laravel::db::{self, Transaction};

use crate::support::blind_index::cnj_index;
use crate::support::cnj::CnjNumber;
use crate::support::key_rotation::{open, rewrap, rotate_column};

/// Rows rewritten.
pub async fn rotate() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        let mut count = rotate_column(
            tx,
            "domicilio_representatives",
            "SELECT id, firm_id, cpf FROM domicilio_representatives ORDER BY id FOR UPDATE",
            "UPDATE domicilio_representatives SET cpf = $1 WHERE firm_id = $2 AND id = $3",
        )
        .await?;
        count += rotate_column(
            tx,
            "domicilio_credentials",
            "SELECT id, firm_id, secret FROM domicilio_credentials ORDER BY id FOR UPDATE",
            "UPDATE domicilio_credentials SET secret = $1 WHERE firm_id = $2 AND id = $3",
        )
        .await?;
        count += rotate_communications(tx).await?;
        count += rotate_openings(tx).await?;
        Ok(count)
    })
    .await
}

#[derive(db::FromRow)]
struct CommunicationRow {
    id: i64,
    firm_id: i64,
    source_process: String,
    content: Option<String>,
}

async fn rotate_communications(tx: &mut Transaction<'_>) -> laravel::Result<u64> {
    let mut after_id = 0_i64;
    let mut count = 0;
    loop {
        let rows = tx
            .query(
                "SELECT id, firm_id, source_process, content FROM domicilio_communications
                 WHERE id > $1 ORDER BY id LIMIT 100 FOR UPDATE",
            )
            .bind(after_id)
            .select_as::<CommunicationRow>()
            .await?;
        if rows.is_empty() {
            return Ok(count);
        }
        for row in rows {
            after_id = row.id;
            count += u64::from(rotate_communication(tx, row).await?);
        }
    }
}

/// The index is computed again for every number that can be read. An unreadable number keeps the index it has.
async fn rotate_communication(tx: &mut Transaction<'_>, row: CommunicationRow) -> laravel::Result<bool> {
    let content = rewrap("domicilio_communications", row.id, row.content.as_deref())?;
    let process = open("domicilio_communications", row.id, Some(&row.source_process))?;
    let index = match process.as_ref().map(|process| CnjNumber::parse(&process.text)) {
        Some(Ok(number)) => Some(cnj_index(row.firm_id, &number)?),
        _ => None,
    };
    let process = process
        .filter(|process| process.stale)
        .map(|process| crypt::encrypt_string(&process.text))
        .transpose()?;
    if content.is_none() && index.is_none() && process.is_none() {
        return Ok(false);
    }
    tx.query(
        "UPDATE domicilio_communications
         SET source_process = COALESCE($1, source_process), content = COALESCE($2, content),
             case_number_index = COALESCE($3, case_number_index)
         WHERE firm_id = $4 AND id = $5",
    )
    .bind(process)
    .bind(content)
    .bind(index)
    .bind(row.firm_id)
    .bind(row.id)
    .update()
    .await?;
    Ok(true)
}

/// The opening log is append-only; the trigger lets only the CPF change, and only inside this transaction.
async fn rotate_openings(tx: &mut Transaction<'_>) -> laravel::Result<u64> {
    tx.query("SELECT set_config('actaz.erasure', 'on', true)")
        .select_one()
        .await?;
    rotate_column(
        tx,
        "domicilio_openings",
        "SELECT id, firm_id, cpf FROM domicilio_openings WHERE cpf IS NOT NULL ORDER BY id",
        "UPDATE domicilio_openings SET cpf = $1 WHERE firm_id = $2 AND id = $3",
    )
    .await
}
