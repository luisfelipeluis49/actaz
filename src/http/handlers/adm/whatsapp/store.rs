//! Writes the data of the connection form. They are saved whatever Meta answers afterwards; what was learnt about the
//! old data is dropped when the account or the number changes.

use laravel::model::{create, update};
use laravel::time::Timestamp;
use serde_json::json;

use super::{ConnectionFields, WhatsappConnectionInput, record_connection_activity};
use crate::models::{User, WhatsappConnection};
use crate::services::crm_funnel;

pub(super) struct Save<'a> {
    pub user: &'a User,
    pub firm_id: i64,
    pub form: &'a WhatsappConnectionInput,
    pub fields: ConnectionFields,
    /// With Meta, new data are not a connection until Meta has answered for them.
    pub asks_meta: bool,
}

pub(super) async fn upsert_connection(save: Save<'_>) -> laravel::Result<()> {
    let existing = WhatsappConnection::query()
        .filter(WhatsappConnection::firm_id.eq(save.firm_id))
        .first()
        .await?;
    match existing {
        Some(conn) => update_connection(save, conn).await,
        None => create_connection(save).await,
    }
}

fn check_expected_revision(conn: &WhatsappConnection, form: &WhatsappConnectionInput) -> laravel::Result<()> {
    let Some(expected) = form.expected_revision else {
        return Err(crm_funnel::field_error(
            "expected_revision",
            "Recarregue a página para obter a revisão atual antes de salvar.",
        ));
    };
    if conn.revision != expected {
        return Err(crm_funnel::field_error(
            "expected_revision",
            "As configurações foram atualizadas em outra aba. Recarregue a página e tente novamente.",
        ));
    }
    Ok(())
}

fn filled(value: &Option<String>) -> Option<String> {
    value
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Blank tokens keep the stored values, so the form never has to re-send secrets.
fn resolve_update_tokens(
    conn: &WhatsappConnection,
    form: &WhatsappConnectionInput,
) -> laravel::Result<(String, String)> {
    let stored = || Some(conn.access_token_encrypted.as_str().to_string()).filter(|s| !s.is_empty());
    let access_token = filled(&form.access_token)
        .or_else(stored)
        .ok_or_else(|| crm_funnel::field_error("access_token", "Informe o token de acesso do System User."))?;
    let verify_token = filled(&form.verify_token).unwrap_or_else(|| conn.verify_token_encrypted.as_str().to_string());
    Ok((access_token, verify_token))
}

/// What the row keeps of the earlier check.
struct Carried {
    same_number: bool,
    same_token: bool,
    status: String,
    error_code: Option<String>,
}

fn carried(conn: &WhatsappConnection, fields: &ConnectionFields, access_token: &str, asks_meta: bool) -> Carried {
    let same_number = conn.waba_id == fields.waba_id && conn.phone_number_id == fields.phone_number_id;
    let same_token = same_number && conn.access_token_encrypted.as_str() == access_token;
    let (status, error_code) = if !asks_meta {
        ("connected".to_string(), None)
    } else if same_token {
        (conn.status.clone(), conn.last_error_code.clone())
    } else {
        ("error".to_string(), Some("not_checked".to_string()))
    };
    Carried {
        same_number,
        same_token,
        status,
        error_code,
    }
}

async fn update_connection(save: Save<'_>, mut conn: WhatsappConnection) -> laravel::Result<()> {
    check_expected_revision(&conn, save.form)?;
    let (access_token, verify_token) = resolve_update_tokens(&conn, save.form)?;
    let kept = carried(&conn, &save.fields, &access_token, save.asks_meta);
    let number = |at: Option<Timestamp>| at.filter(|_| kept.same_number);
    let (verified_at, subscribed_at) = (number(conn.number_verified_at), number(conn.subscribed_at));
    let (unreadable_at, webhook_at) = (number(conn.unreadable_message_at), number(conn.last_webhook_at));
    let checked_at = conn.checked_at.filter(|_| kept.same_token);
    let app_name = conn.app_name.clone().filter(|_| kept.same_token);
    let verified_name = conn.verified_name.clone().filter(|_| kept.same_number);
    let meta_display_phone = conn.meta_display_phone.clone().filter(|_| kept.same_number);
    let next_revision = conn.revision + 1;
    let conn_id = conn.id;
    update!(conn {
        waba_id: save.fields.waba_id.clone(),
        phone_number_id: save.fields.phone_number_id.clone(),
        display_phone_number: save.fields.display_phone.clone(),
        access_token_encrypted: access_token,
        verify_token_encrypted: verify_token,
        status: kept.status,
        last_error_code: kept.error_code,
        revision: next_revision,
        configured_by_user_id: Some(save.user.id),
        configured_at: Some(laravel::now().timestamp()),
        number_verified_at: verified_at,
        subscribed_at: subscribed_at,
        checked_at: checked_at,
        unreadable_message_at: unreadable_at,
        last_webhook_at: webhook_at,
        app_name: app_name,
        verified_name: verified_name,
        meta_display_phone: meta_display_phone,
    })
    .await?;
    record_saved(&save, "whatsapp.connection.updated", conn_id, next_revision).await
}

fn required_create_tokens(form: &WhatsappConnectionInput) -> laravel::Result<(String, String)> {
    let access_token = filled(&form.access_token)
        .ok_or_else(|| crm_funnel::field_error("access_token", "Informe o token de acesso do System User."))?;
    let verify_token = filled(&form.verify_token)
        .ok_or_else(|| crm_funnel::field_error("verify_token", "Informe o token de verificação do webhook."))?;
    Ok((access_token, verify_token))
}

async fn create_connection(save: Save<'_>) -> laravel::Result<()> {
    let (access_token, verify_token) = required_create_tokens(save.form)?;
    let status = if save.asks_meta { "error" } else { "connected" };
    let conn = create!(WhatsappConnection {
        firm_id: save.firm_id,
        waba_id: save.fields.waba_id.clone(),
        phone_number_id: save.fields.phone_number_id.clone(),
        display_phone_number: save.fields.display_phone.clone(),
        access_token_encrypted: access_token,
        verify_token_encrypted: verify_token,
        status: status.to_string(),
        last_error_code: save.asks_meta.then(|| "not_checked".to_string()),
        revision: 1,
        configured_by_user_id: Some(save.user.id),
        configured_at: Some(laravel::now().timestamp()),
    })
    .await?;
    record_saved(&save, "whatsapp.connection.created", conn.id, 1).await
}

async fn record_saved(save: &Save<'_>, action: &str, conn_id: i64, revision: i64) -> laravel::Result<()> {
    record_connection_activity(
        save.user,
        save.firm_id,
        action,
        conn_id,
        json!({
            "waba_id": save.fields.waba_id,
            "phone_number_id": save.fields.phone_number_id,
            "revision": revision,
        }),
    )
    .await
}
