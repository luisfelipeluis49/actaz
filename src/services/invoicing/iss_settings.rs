//! The firm's one ISS rate, used by the invoice and by the note (#473, ADR 0086).

use laravel::db::{self, Transaction};
use serde::Serialize;
use serde_json::json;

use crate::models::{Firm, FirmPolicy, User};
use crate::services::nfse::{self, fee_rules::MAX_ISS_RATE_BPS};

use super::{field_error, lock_firm};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct IssSettings {
    /// The rate of the city, in basis points.
    pub iss_rate_bps: Option<i32>,
    /// Clients that are companies withhold ISS.
    pub iss_withheld: bool,
    /// The firm pays ISS per professional, so nobody withholds it.
    pub iss_fixo: bool,
}

/// Rates typed before there was one place for them, when they differ or are above the maximum. Until somebody answers,
/// `iss_rate_bps` stays empty, and no note or withheld ISS is calculated.
pub async fn iss_rate_options(firm_id: i64) -> laravel::Result<Vec<i32>> {
    let rows = db::query!("SELECT unnest(iss_rate_options) AS rate FROM firms WHERE id={firm_id}")
        .select_as::<(i32,)>()
        .await?;
    Ok(rows.into_iter().map(|(rate,)| rate).collect())
}

pub async fn iss_settings(firm_id: i64) -> laravel::Result<IssSettings> {
    db::query!("SELECT iss_rate_bps,iss_withheld,iss_fixo FROM firms WHERE id={firm_id}")
        .select_one_as::<IssSettings>()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

/// Saves the ISS settings. The note calculates with the rate and turning retention off has the same
/// effect as a 0% rate, so only an administrator changes either `iss_rate_bps` or `iss_withheld`.
pub async fn save_iss_settings(firm: &Firm, actor: &User, new: IssSettings) -> laravel::Result<()> {
    let is_admin = FirmPolicy::manage_site_identity(actor, firm).await;
    let current = iss_settings(firm.id).await?;
    ensure_iss_change_authorized(current, new, is_admin)?;
    if let Some(rate) = new.iss_rate_bps {
        ensure_acceptable_rate(firm.id, rate).await?;
    }
    if new.iss_withheld && !new.iss_fixo && new.iss_rate_bps.is_none() {
        return Err(field_error(
            "iss_rate_percent",
            "Informe a alíquota de ISS da prefeitura para reter ISS.",
        ));
    }
    db::transaction(async |tx| {
        lock_firm(tx, firm.id).await?;
        let old = tx
            .query("SELECT iss_rate_bps,iss_withheld,iss_fixo FROM firms WHERE id=$1")
            .bind(firm.id)
            .select_one_as::<IssSettings>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        ensure_iss_change_authorized(old, new, is_admin)?;
        store_tx(tx, firm.id, new).await?;
        audit_tx(tx, firm.id, actor.id, (old, new)).await
    })
    .await
}

fn ensure_iss_change_authorized(old: IssSettings, new: IssSettings, is_admin: bool) -> laravel::Result<()> {
    if old.iss_withheld != new.iss_withheld && !is_admin {
        return Err(laravel::abort(403));
    }
    if old.iss_rate_bps != new.iss_rate_bps && !is_admin {
        return Err(field_error(
            "iss_rate_percent",
            "Só um administrador do escritório pode alterar a alíquota de ISS.",
        ));
    }
    Ok(())
}

async fn ensure_acceptable_rate(firm_id: i64, rate: i32) -> laravel::Result<()> {
    if !(1..=MAX_ISS_RATE_BPS).contains(&rate) {
        return Err(field_error(
            "iss_rate_percent",
            "Informe uma alíquota entre 0,01% e 5,00%, o máximo do ISS (LC 116/2003, art. 8º, II).",
        ));
    }
    match nfse::iss_rate_refusal(firm_id, rate).await? {
        Some(refusal) => Err(field_error("iss_rate_percent", &refusal)),
        None => Ok(()),
    }
}

/// A new rate changes the note, so a preview that is open must be read again (`revision`).
async fn store_tx(tx: &mut Transaction<'_>, firm_id: i64, new: IssSettings) -> laravel::Result<()> {
    tx.query(
        "UPDATE firms SET iss_rate_bps=$1,iss_withheld=$2,iss_fixo=$3,updated_at=now(),
            iss_rate_options=CASE WHEN $1::integer IS NULL THEN iss_rate_options END
         WHERE id=$4",
    )
    .bind(new.iss_rate_bps)
    .bind(new.iss_withheld)
    .bind(new.iss_fixo)
    .bind(firm_id)
    .update()
    .await?;
    tx.query("UPDATE firm_nfse_settings SET revision=revision+1,updated_at=now() WHERE firm_id=$1")
        .bind(firm_id)
        .update()
        .await?;
    Ok(())
}

async fn audit_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    actor_id: i64,
    (old, new): (IssSettings, IssSettings),
) -> laravel::Result<()> {
    tx.query("INSERT INTO activity_log (firm_id,user_id,action,subject_type,subject_id,metadata,created_at) VALUES ($1,$2,'finance.invoice.iss_settings_updated','Firm',$3,$4,now())")
        .bind(firm_id)
        .bind(actor_id)
        .bind(firm_id)
        .bind(json!({"kind":"iss_settings","before":old,"after":new}))
        .insert()
        .await?;
    Ok(())
}
