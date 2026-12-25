//! Values that nobody can bring back. The operator names them (`--accept-lost <table>:<id>`), the activity log keeps
//! that, and from then on they no longer hold the command at exit code 1.

use laravel::console::Console;
use laravel::db;
use laravel::model::create;
use serde_json::json;

use crate::models::ActivityLog;
use crate::services::filing_proofs::migration::can_be_moved;
use crate::support::key_rotation::{Fault, Skipped};

const ACTION: &str = "keys.loss_accepted";

struct Loss {
    table: &'static str,
    /// Text, because a few tables have a UUID.
    id: String,
    fault: Fault,
    values: u64,
}

/// Writes down the losses that the operator names. Only what this run listed can be accepted, and no file that the Vault
/// can still take. Returns `false` when one of the names was refused.
pub async fn accept(console: &mut Console, skipped: &Skipped, names: &[String]) -> laravel::Result<bool> {
    let mut all_accepted = true;
    for name in names {
        let losses = losses_of(skipped, name);
        if losses.is_empty() {
            console.error(format!("--accept-lost {name}: esta rotação não listou esse registro."));
            all_accepted = false;
        }
        for loss in losses {
            all_accepted &= accept_one(console, &loss).await?;
        }
    }
    Ok(all_accepted)
}

async fn accept_one(console: &mut Console, loss: &Loss) -> laravel::Result<bool> {
    let Loss { table, id, .. } = loss;
    if loss.fault == Fault::OutsideVault && can_be_moved(id.parse()?).await? {
        console.error(format!(
            "--accept-lost {table}:{id}: o arquivo ainda abre. Rode vault:migrate-filing-proofs."
        ));
        return Ok(false);
    }
    create!(ActivityLog {
        firm_id: None,
        user_id: None,
        action: ACTION.to_string(),
        subject_type: Some(table.to_string()),
        subject_id: id.parse::<i64>().ok(),
        subject_key: Some(id.clone()),
        metadata: json!({ "fault": format!("{:?}", loss.fault), "values": loss.values }),
        created_at: laravel::now().timestamp(),
    })
    .await?;
    console.line(format!("{table}:{id}: perda aceita e registrada."));
    Ok(true)
}

fn losses_of(skipped: &Skipped, name: &str) -> Vec<Loss> {
    let Some((wanted, id)) = name.split_once(':') else {
        return Vec::new();
    };
    let of_the_table = skipped.iter().filter(|((table, _), _)| *table == wanted);
    of_the_table
        .filter_map(|((table, fault), listed)| {
            Some(Loss {
                table,
                id: id.to_owned(),
                fault: *fault,
                values: listed.of(id)?,
            })
        })
        .collect()
}

/// Takes the accepted losses off the list and returns how many values they are. A record that lost more values than were
/// accepted stays on it.
pub async fn take_off_accepted(skipped: &mut Skipped) -> laravel::Result<u64> {
    let accepted = db::query!(
        "SELECT subject_type, subject_key, metadata->>'fault', MAX((metadata->>'values')::bigint)
         FROM activity_log WHERE action = {ACTION} AND subject_type IS NOT NULL AND subject_key IS NOT NULL
         GROUP BY 1, 2, 3"
    )
    .select_as::<(String, String, String, i64)>()
    .await?;
    let mut taken = 0;
    for (accepted_table, id, accepted_fault, values) in accepted {
        let entry = skipped
            .iter_mut()
            .find(|((table, fault), _)| *table == accepted_table && format!("{fault:?}") == accepted_fault);
        if let Some((_, listed)) = entry {
            taken += listed.take_up_to(&id, values.unsigned_abs());
        }
    }
    skipped.retain(|_, values| values.total() > 0);
    Ok(taken)
}
