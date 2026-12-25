//! Values that nobody can bring back. The operator names them (`--accept-lost <table>:<id>`), the activity log keeps
//! that, and from then on they no longer hold the command at exit code 1.

use laravel::console::Console;
use laravel::db;
use serde_json::json;

use crate::models::activity_log::record_activity;
use crate::support::key_rotation::{Fault, Skipped};

const ACTION: &str = "keys.loss_accepted";

/// Writes down the losses that the operator names. Only what this run listed can be accepted. Returns `false` when one
/// of the names is not on the list.
pub async fn accept(console: &mut Console, skipped: &Skipped, names: &[String]) -> laravel::Result<bool> {
    let mut all_known = true;
    for name in names {
        let found = entries_of(skipped, name);
        if found.is_empty() {
            console.error(format!("--accept-lost {name}: esta rotação não listou esse registro."));
            all_known = false;
        }
        for (table, id, fault, values) in found {
            let metadata = json!({ "fault": format!("{fault:?}"), "values": values });
            record_activity(None, None, ACTION, Some(table), Some(id), metadata).await?;
            console.line(format!("{table}:{id}: perda aceita e registrada."));
        }
    }
    Ok(all_known)
}

fn entries_of(skipped: &Skipped, name: &str) -> Vec<(&'static str, i64, Fault, u64)> {
    let Some((wanted, id)) = name.split_once(':') else {
        return Vec::new();
    };
    let Ok(number) = id.parse::<i64>() else {
        return Vec::new();
    };
    skipped
        .iter()
        .filter(|((table, _), _)| *table == wanted)
        .filter_map(|((table, fault), values)| Some((*table, number, *fault, values.of(id)?)))
        .collect()
}

/// Takes the accepted losses off the list and returns how many values they are. A record that lost more values than were
/// accepted stays on it.
pub async fn take_off_accepted(skipped: &mut Skipped) -> laravel::Result<u64> {
    let accepted = db::query!(
        "SELECT subject_type, subject_id, metadata->>'fault', MAX((metadata->>'values')::bigint)
         FROM activity_log WHERE action = {ACTION} AND subject_type IS NOT NULL AND subject_id IS NOT NULL
         GROUP BY 1, 2, 3"
    )
    .select_as::<(String, i64, String, i64)>()
    .await?;
    let mut taken = 0;
    for (accepted_table, id, accepted_fault, values) in accepted {
        let entry = skipped
            .iter_mut()
            .find(|((table, fault), _)| *table == accepted_table && format!("{fault:?}") == accepted_fault);
        if let Some((_, listed)) = entry {
            taken += listed.take_up_to(&id.to_string(), values.unsigned_abs());
        }
    }
    skipped.retain(|_, values| values.total() > 0);
    Ok(taken)
}
