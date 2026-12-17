use super::*;

pub async fn bank_details(firm_id: i64, contact_id: i64) -> laravel::Result<Option<String>> {
    let value = db::query!(
        "SELECT details_encrypted FROM client_fund_bank_details WHERE firm_id={firm_id} AND contact_id={contact_id}"
    )
    .scalar::<Encrypted<String>>()
    .await?;
    Ok(value.map(|details| details.as_str().to_owned()))
}

pub async fn set_bank_details(firm_id: i64, contact_id: i64, details: &str, audit_user_id: i64) -> laravel::Result<()> {
    if details.trim().is_empty() || details.chars().count() > 500 {
        return Err(field_error(
            "bank_details",
            "Informe os dados bancários ou a chave PIX (até 500 caracteres).",
        ));
    }
    let encrypted = crypt::encrypt_string(details.trim())?;
    db::transaction(async |tx| {
        lock_firm(tx,firm_id).await?; ensure_client(tx,firm_id,contact_id).await?;
        let balance=tx.query("SELECT COALESCE(sum(r.gross_cents) FILTER (WHERE rr.receipt_id IS NULL),0)-COALESCE(sum(x.used_cents),0)
            FROM client_fund_receipts r LEFT JOIN client_fund_receipt_reversals rr ON rr.firm_id=r.firm_id AND rr.receipt_id=r.id
            LEFT JOIN LATERAL (SELECT sum(i.gross_cents) used_cents FROM client_fund_statement_items i
                JOIN client_fund_statements s ON s.firm_id=i.firm_id AND s.id=i.statement_id WHERE i.firm_id=r.firm_id AND i.receipt_id=r.id
                AND NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals sr WHERE sr.firm_id=s.firm_id AND sr.statement_id=s.id)) x ON TRUE
            WHERE r.firm_id=$1 AND r.contact_id=$2")
            .bind(firm_id).bind(contact_id).scalar::<i64>().await?.unwrap_or(0);
        if balance == 0 { return Err(field_error("contact_id", "Não há saldo pendente para cadastrar dados de transferência.")); }
        tx.query("INSERT INTO client_fund_bank_details(firm_id,contact_id,details_encrypted,updated_at) VALUES($1,$2,$3,now()) ON CONFLICT(firm_id,contact_id) DO UPDATE SET details_encrypted=EXCLUDED.details_encrypted,updated_at=now()")
            .bind(firm_id).bind(contact_id).bind(encrypted).insert().await?;
        audit(tx,firm_id,audit_user_id,"finance.client_fund.bank_details.updated","Contact",contact_id,json!({"kind":"bank_details"})).await?;
        Ok(())
    }).await
}

pub async fn delete_bank_details(firm_id: i64, contact_id: i64, audit_user_id: i64) -> laravel::Result<()> {
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        ensure_client(tx, firm_id, contact_id).await?;
        tx.query("DELETE FROM client_fund_bank_details WHERE firm_id=$1 AND contact_id=$2")
            .bind(firm_id)
            .bind(contact_id)
            .delete()
            .await?;
        audit(
            tx,
            firm_id,
            audit_user_id,
            "finance.client_fund.bank_details.deleted",
            "Contact",
            contact_id,
            json!({"kind":"bank_details"}),
        )
        .await?;
        Ok(())
    })
    .await
}

pub fn csv_cell(value: &str) -> String {
    let safe = if value.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{value}")
    } else {
        value.to_owned()
    };
    format!("\"{}\"", safe.replace('"', "\"\""))
}
