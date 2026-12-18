use laravel::db;
use laravel::model::update;

use crate::models::{BreakGlassRequest, LgpdGovernanceRecord, SecurityIncident, SecurityIncidentEvent, UserTwoFactor};
use crate::services::retention::with_erasure;

pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    let mut rotated = rotate_break_glass().await?;
    rotated += rotate_two_factor().await?;
    rotated += rotate_incidents().await?;
    rotated += with_erasure(async || rotate_incident_events().await).await?;
    rotated += rotate_governance_records().await?;
    record_rotation().await?;
    Ok(rotated)
}

async fn rotate_break_glass() -> laravel::Result<u64> {
    let mut rotated = 0u64;
    for mut row in BreakGlassRequest::query().get().await? {
        let stale = row.justification_encrypted.uses_previous_key()
            || row
                .decision_note_encrypted
                .as_ref()
                .is_some_and(|n| n.uses_previous_key());
        if !stale {
            continue;
        }
        let just = row.justification_encrypted.as_str().to_string();
        let note = row.decision_note_encrypted.as_ref().map(|n| n.as_str().to_string());
        update!(row {
            justification_encrypted: just,
            decision_note_encrypted: note,
        })
        .await?;
        rotated += 1;
    }
    Ok(rotated)
}

async fn rotate_two_factor() -> laravel::Result<u64> {
    let mut rotated = 0u64;
    for mut row in UserTwoFactor::query().get().await? {
        let stale =
            row.totp_secret_encrypted.uses_previous_key() || row.recovery_codes_hashes_encrypted.uses_previous_key();
        if !stale {
            continue;
        }
        let secret = row.totp_secret_encrypted.as_str().to_string();
        let codes = row.recovery_codes_hashes_encrypted.as_str().to_string();
        update!(row {
            totp_secret_encrypted: secret,
            recovery_codes_hashes_encrypted: codes,
        })
        .await?;
        rotated += 1;
    }
    Ok(rotated)
}

async fn rotate_incidents() -> laravel::Result<u64> {
    let mut rotated = 0u64;
    for mut row in SecurityIncident::query().get().await? {
        if !row.containment_measures_encrypted.uses_previous_key() {
            continue;
        }
        let measures = row.containment_measures_encrypted.as_str().to_string();
        update!(row {
            containment_measures_encrypted: measures,
        })
        .await?;
        rotated += 1;
    }
    Ok(rotated)
}

async fn rotate_incident_events() -> laravel::Result<u64> {
    let mut count = 0u64;
    let rows = SecurityIncidentEvent::query()
        .filter(SecurityIncidentEvent::summary_encrypted.is_not_null())
        .get()
        .await?;
    for mut r in rows {
        if let Some(enc) = r.summary_encrypted.as_ref()
            && enc.uses_previous_key()
        {
            let text = enc.as_str().to_string();
            update!(r {
                summary_encrypted: Some(text),
            })
            .await?;
            count += 1;
        }
    }
    Ok(count)
}

async fn rotate_governance_records() -> laravel::Result<u64> {
    let mut rotated = 0u64;
    for mut row in LgpdGovernanceRecord::query().get().await? {
        if !row.notes_encrypted.as_ref().is_some_and(|n| n.uses_previous_key()) {
            continue;
        }
        let notes = row.notes_encrypted.as_ref().map(|n| n.as_str().to_string());
        update!(row { notes_encrypted: notes }).await?;
        rotated += 1;
    }
    Ok(rotated)
}

async fn record_rotation() -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    db::query!(
        "INSERT INTO firm_security_policies (firm_id, last_key_rotation_at, created_at, updated_at)
         SELECT id, {now}, {now}, {now} FROM firms
         ON CONFLICT (firm_id) DO UPDATE SET last_key_rotation_at = {now}, updated_at = {now}"
    )
    .statement()
    .await?;
    Ok(())
}
