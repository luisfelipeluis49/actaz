use laravel::crypt::{self, Encrypted};
use laravel::db::{self};
use serde_json::json;

use super::{audit_tx, field_error, lock_firm, valid_date};

pub async fn update_nsfe(
    firm_id: i64,
    invoice_id: i64,
    number: Option<&str>,
    issued_on: Option<&str>,
    xml: Option<&str>,
    audit_user_id: i64,
) -> laravel::Result<bool> {
    if number.is_some() != issued_on.is_some()
        || number.is_some_and(|v| v.trim().is_empty() || v.len() > 80)
        || issued_on.is_some_and(|v| !valid_date(v))
        || (number.is_none() && issued_on.is_some())
        || xml.is_some_and(|value| value.len() > 1_048_576 || !is_well_formed_xml(value))
    {
        return Err(field_error("nsfe_number", "Informe os dados da NFS-e válidos."));
    }
    db::transaction(async |tx| {
        let current = tx.query("SELECT status,nsfe_number,nsfe_issued_on::text,nsfe_xml_encrypted FROM invoices WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id)
            .bind(invoice_id)
            .select_one_as::<(String,Option<String>,Option<String>,Option<Encrypted<String>>)>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        if !matches!(current.0.as_str(), "emitida" | "cancelada") { return Err(laravel::abort(404)); }
        let submitted_xml = xml.map(str::to_owned).or_else(|| current.3.as_ref().map(|value| value.as_str().to_owned()));
        let current_xml = current.3.as_ref().map(|value| value.as_str());
        if current.1.as_deref() == number && current.2.as_deref() == issued_on && current_xml == submitted_xml.as_deref() {
            return Ok(false);
        }
        if current.1.is_some() || current.2.is_some() || current.3.is_some() {
            return Err(field_error("nsfe_number", "Os dados da NFS-e já foram registrados e não podem ser alterados."));
        }
        if number.is_none() && submitted_xml.is_none() {
            return Err(field_error("nsfe_number", "Informe os dados da NFS-e ou anexe o XML."));
        }
        let encrypted_xml = submitted_xml.as_deref().map(crypt::encrypt_string).transpose()?;
        tx.query("SELECT set_config('actaz.invoice_nsfe_write','on',true)").statement().await?;
        tx.query("UPDATE invoices SET nsfe_number=$1,nsfe_issued_on=$2::date,nsfe_xml_encrypted=$3 WHERE firm_id=$4 AND id=$5")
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
        .await?;
        Ok(true)
    })
    .await
}

pub fn is_well_formed_xml(value: &str) -> bool {
    use xmlparser::{ElementEnd, Token, Tokenizer};

    let mut stack = Vec::<String>::new();
    let mut pending_name: Option<String> = None;
    let mut attributes = std::collections::BTreeSet::<String>::new();
    let mut root_count = 0usize;
    for token in Tokenizer::from(value) {
        let Ok(token) = token else { return false };
        match token {
            Token::DtdStart { .. } | Token::EmptyDtd { .. } | Token::EntityDeclaration { .. } => return false,
            Token::ElementStart { prefix, local, .. } => {
                let name = if prefix.as_str().is_empty() {
                    local.as_str().to_owned()
                } else {
                    format!("{}:{}", prefix.as_str(), local.as_str())
                };
                pending_name = Some(name);
                attributes.clear();
            }
            Token::Attribute { prefix, local, .. } => {
                let name = if prefix.as_str().is_empty() {
                    local.as_str().to_owned()
                } else {
                    format!("{}:{}", prefix.as_str(), local.as_str())
                };
                if !attributes.insert(name) {
                    return false;
                }
            }
            Token::ElementEnd { end, .. } => match end {
                ElementEnd::Open => {
                    let Some(name) = pending_name.take() else { return false };
                    if stack.is_empty() {
                        root_count += 1;
                    }
                    stack.push(name);
                }
                ElementEnd::Empty => {
                    let Some(_) = pending_name.take() else { return false };
                    if stack.is_empty() {
                        root_count += 1;
                    }
                }
                ElementEnd::Close(prefix, local) => {
                    if pending_name.is_some() {
                        return false;
                    }
                    let name = if prefix.as_str().is_empty() {
                        local.as_str().to_owned()
                    } else {
                        format!("{}:{}", prefix.as_str(), local.as_str())
                    };
                    if stack.pop().as_deref() != Some(name.as_str()) {
                        return false;
                    }
                }
            },
            Token::Text { text } if stack.is_empty() && !text.as_str().trim().is_empty() => return false,
            Token::Cdata { .. } if stack.is_empty() => return false,
            _ => {}
        }
    }
    root_count == 1 && stack.is_empty() && pending_name.is_none()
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
