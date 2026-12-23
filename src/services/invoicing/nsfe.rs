use laravel::crypt::{self, Encrypted};
use laravel::db::{self, Transaction};
use serde_json::json;
use std::collections::BTreeSet;

use super::{audit_tx, field_error, lock_firm, valid_date};

pub async fn update_nsfe(
    firm_id: i64,
    invoice_id: i64,
    number: Option<&str>,
    issued_on: Option<&str>,
    xml: Option<&str>,
    audit_user_id: i64,
) -> laravel::Result<bool> {
    validate_nsfe_input(number, issued_on, xml)?;
    db::transaction(async |tx| record_nsfe_tx(tx, firm_id, invoice_id, number, issued_on, xml, audit_user_id).await)
        .await
}

/// Field-level checks for NFS-e data, run before any encryption or DB access.
fn validate_nsfe_input(number: Option<&str>, issued_on: Option<&str>, xml: Option<&str>) -> laravel::Result<()> {
    if number.is_some() != issued_on.is_some()
        || number.is_some_and(|v| v.trim().is_empty() || v.len() > 80)
        || issued_on.is_some_and(|v| !valid_date(v))
        || (number.is_none() && issued_on.is_some())
        || xml.is_some_and(|value| value.len() > 1_048_576 || !is_well_formed_xml(value))
    {
        return Err(field_error("nsfe_number", "Informe os dados da NFS-e válidos."));
    }
    Ok(())
}

async fn record_nsfe_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    invoice_id: i64,
    number: Option<&str>,
    issued_on: Option<&str>,
    xml: Option<&str>,
    audit_user_id: i64,
) -> laravel::Result<bool> {
    lock_firm(tx, firm_id).await?;
    let current = locked_nsfe_row(tx, firm_id, invoice_id).await?;
    crate::services::nfse::ensure_manual_nsfe_allowed_tx(tx, firm_id, invoice_id).await?;
    let submitted_xml = xml
        .map(str::to_owned)
        .or_else(|| current.3.as_ref().map(|value| value.as_str().to_owned()));
    let current_xml = current.3.as_ref().map(|value| value.as_str());
    if current.1.as_deref() == number && current.2.as_deref() == issued_on && current_xml == submitted_xml.as_deref() {
        return Ok(false);
    }
    if current.1.is_some() || current.2.is_some() || current.3.is_some() {
        return Err(field_error(
            "nsfe_number",
            "Os dados da NFS-e já foram registrados e não podem ser alterados.",
        ));
    }
    if number.is_none() && submitted_xml.is_none() {
        return Err(field_error("nsfe_number", "Informe os dados da NFS-e ou anexe o XML."));
    }
    let encrypted_xml = submitted_xml.as_deref().map(crypt::encrypt_string).transpose()?;
    write_nsfe(tx, firm_id, invoice_id, number, issued_on, encrypted_xml, audit_user_id).await?;
    Ok(true)
}

/// Locks an emitted or cancelled invoice and returns `(status, number, issued_on, xml)`.
async fn locked_nsfe_row(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    invoice_id: i64,
) -> laravel::Result<(String, Option<String>, Option<String>, Option<Encrypted<String>>)> {
    let current = tx.query("SELECT status,nsfe_number,nsfe_issued_on::text,nsfe_xml_encrypted FROM invoices WHERE firm_id=$1 AND id=$2 FOR UPDATE")
        .bind(firm_id)
        .bind(invoice_id)
        .select_one_as::<(String,Option<String>,Option<String>,Option<Encrypted<String>>)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if !matches!(current.0.as_str(), "emitida" | "cancelada") {
        return Err(laravel::abort(404));
    }
    Ok(current)
}

/// Stores the NFS-e number, issue date and encrypted XML while the NFS-e write guard is on, then audits it.
async fn write_nsfe(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    invoice_id: i64,
    number: Option<&str>,
    issued_on: Option<&str>,
    encrypted_xml: Option<String>,
    audit_user_id: i64,
) -> laravel::Result<()> {
    tx.query("SELECT set_config('actaz.invoice_nsfe_write','on',true)")
        .statement()
        .await?;
    tx.query(
        "UPDATE invoices SET nsfe_number=$1,nsfe_issued_on=$2::date,nsfe_xml_encrypted=$3 WHERE firm_id=$4 AND id=$5",
    )
    .bind(number)
    .bind(issued_on)
    .bind(encrypted_xml)
    .bind(firm_id)
    .bind(invoice_id)
    .update()
    .await?;
    audit_tx(
        tx,
        firm_id,
        audit_user_id,
        "finance.invoice.nsfe_recorded",
        invoice_id,
        json!({"kind":"invoice"}),
    )
    .await
}

/// Element-nesting state threaded through the token stream by `is_well_formed_xml`.
#[derive(Default)]
struct XmlShape {
    open: Vec<String>,
    pending_name: Option<String>,
    attributes: BTreeSet<String>,
    roots: usize,
}

impl XmlShape {
    fn start_tag(&mut self, name: String) {
        self.pending_name = Some(name);
        self.attributes.clear();
    }

    fn at_top_level(&self) -> bool {
        self.open.is_empty()
    }

    fn count_root_if_top_level(&mut self) {
        if self.at_top_level() {
            self.roots += 1;
        }
    }

    fn open_tag(&mut self) -> bool {
        let Some(name) = self.pending_name.take() else {
            return false;
        };
        self.count_root_if_top_level();
        self.open.push(name);
        true
    }

    fn empty_tag(&mut self) -> bool {
        if self.pending_name.take().is_none() {
            return false;
        }
        self.count_root_if_top_level();
        true
    }

    fn close_tag(&mut self, name: &str) -> bool {
        self.pending_name.is_none() && self.open.pop().as_deref() == Some(name)
    }

    fn is_complete(&self) -> bool {
        self.roots == 1 && self.at_top_level() && self.pending_name.is_none()
    }
}

/// Joins a namespace prefix and local name as written in the document.
fn qualified_name(prefix: &str, local: &str) -> String {
    if prefix.is_empty() {
        local.to_owned()
    } else {
        format!("{prefix}:{local}")
    }
}

pub fn is_well_formed_xml(value: &str) -> bool {
    use xmlparser::{ElementEnd, Token, Tokenizer};

    let mut shape = XmlShape::default();
    for token in Tokenizer::from(value) {
        let Ok(token) = token else { return false };
        let accepted = match token {
            Token::DtdStart { .. } | Token::EmptyDtd { .. } | Token::EntityDeclaration { .. } => false,
            Token::ElementStart { prefix, local, .. } => {
                shape.start_tag(qualified_name(prefix.as_str(), local.as_str()));
                true
            }
            Token::Attribute { prefix, local, .. } => {
                shape.attributes.insert(qualified_name(prefix.as_str(), local.as_str()))
            }
            Token::ElementEnd { end, .. } => match end {
                ElementEnd::Open => shape.open_tag(),
                ElementEnd::Empty => shape.empty_tag(),
                ElementEnd::Close(prefix, local) => shape.close_tag(&qualified_name(prefix.as_str(), local.as_str())),
            },
            Token::Text { text } => !shape.at_top_level() || text.as_str().trim().is_empty(),
            Token::Cdata { .. } => !shape.at_top_level(),
            _ => true,
        };
        if !accepted {
            return false;
        }
    }
    shape.is_complete()
}

pub async fn nsfe_xml(firm_id: i64, invoice_id: i64) -> laravel::Result<Option<String>> {
    // TODO(#59): move encrypted tax XML into the document vault.
    let value = db::query!("SELECT nsfe_xml_encrypted FROM invoices WHERE firm_id={firm_id} AND id={invoice_id} AND status IN ('emitida','cancelada')")
        .scalar::<Option<Encrypted<String>>>().await?.flatten();
    Ok(value.map(|value| value.as_str().to_owned()))
}

pub async fn update_iss_settings(
    firm_id: i64,
    iss_retention_bps: i32,
    iss_fixo: bool,
    audit_user_id: i64,
) -> laravel::Result<()> {
    if !(0..=10_000).contains(&iss_retention_bps) {
        return Err(field_error(
            "iss_retention_percent",
            "Informe uma alíquota entre 0% e 100%.",
        ));
    }
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        tx.query("UPDATE firms SET iss_retention_bps=$1,iss_fixo=$2,updated_at=now() WHERE id=$3")
            .bind(iss_retention_bps)
            .bind(iss_fixo)
            .bind(firm_id)
            .update()
            .await?;
        tx.query("INSERT INTO activity_log (firm_id,user_id,action,subject_type,subject_id,metadata,created_at) VALUES ($1,$2,'finance.invoice.iss_settings_updated','Firm',$3,$4,now())")
            .bind(firm_id)
            .bind(audit_user_id)
            .bind(firm_id)
            .bind(json!({"kind":"iss_retention"}))
            .insert()
            .await?;
        Ok(())
    })
    .await
}
