use super::*;

pub(super) struct Protected {
    pub(super) contact: i64,
    receipt: i64,
    pub(super) second_receipt: i64,
    pub(super) authorization: i64,
    pub(super) statement: i64,
}

struct Old {
    receipt: String,
    clause: String,
    document_reference: String,
    tax: String,
    proof_reference: String,
    statement_reason: String,
    receipt_reason: String,
    bank: String,
}

pub(super) async fn seed_protected(firm_id: i64, admin: &User, member_id: i64) -> laravel::Result<Protected> {
    let contact = client(firm_id, "Cliente com campos criptografados").await?;
    let holding = account(firm_id, admin, "transitoria_terceiros", "Custódia").await?;
    let office = account(firm_id, admin, "banco", "Sociedade").await?;
    let receipt_id = receipt(firm_id, admin, member_id, contact, holding, None, "2027-05-10", 5_000).await?;
    let second_receipt = receipt(firm_id, admin, member_id, contact, holding, None, "2027-05-11", 1_000).await?;
    let authorization = clause_and_bank(firm_id, admin, member_id, contact).await?;
    let statement = client_funds::create_statement(
        firm_id,
        client_funds::NewStatement {
            receipt_ids: &[receipt_id],
            fee_cents: 0,
            fee_for: None,
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 100,
            tax_description: Some("Retenção protegida"),
            holding_account_id: holding,
            firm_account_id: office,
            destination_account_id: office,
            transferred_on: "2027-05-18",
            proof_reference: "TRF-protegida",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    Ok(Protected {
        contact,
        receipt: receipt_id,
        second_receipt,
        authorization,
        statement,
    })
}

async fn clause_and_bank(firm_id: i64, admin: &User, member_id: i64, contact: i64) -> laravel::Result<i64> {
    let authorization = client_funds::create_fee_authorization(
        firm_id,
        contact,
        None,
        "clausula_contratual",
        "Contrato protegido",
        Some("Cláusula protegida"),
        None,
        member_id,
        admin.id,
    )
    .await?;
    client_funds::set_bank_details(firm_id, contact, "pix-protegido@example.test", admin.id).await?;
    Ok(authorization)
}

async fn reverse_protected(
    firm_id: i64,
    admin: &User,
    member_id: i64,
    statement_id: i64,
    second_receipt_id: i64,
) -> laravel::Result<(i64, i64)> {
    client_funds::reverse_statement(
        firm_id,
        statement_id,
        client_funds::NewReversal {
            reversed_on: "2027-05-19",
            reason: "Estorno de prestação",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    client_funds::reverse_receipt(
        firm_id,
        second_receipt_id,
        client_funds::NewReversal {
            reversed_on: "2027-05-20",
            reason: "Estorno de recibo",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    reversal_ids(firm_id, statement_id, second_receipt_id).await
}

async fn reversal_ids(firm_id: i64, statement_id: i64, second_receipt_id: i64) -> laravel::Result<(i64, i64)> {
    let statement_reversal_id = query!(
        "SELECT id FROM client_fund_statement_reversals WHERE firm_id={firm_id} AND statement_id={statement_id}"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let receipt_reversal_id = query!(
        "SELECT id FROM client_fund_receipt_reversals WHERE firm_id={firm_id} AND receipt_id={second_receipt_id}"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    Ok((statement_reversal_id, receipt_reversal_id))
}

fn previous_key_values() -> laravel::Result<Old> {
    let old = Encrypter::new(OLD_KEY, Cipher::Aes256Cbc)?;
    Ok(Old {
        receipt: old.encrypt_string("Descrição antiga")?,
        clause: old.encrypt_string("Cláusula antiga")?,
        document_reference: old.encrypt_string("Contrato antigo")?,
        tax: old.encrypt_string("Tributo antigo")?,
        proof_reference: old.encrypt_string("Comprovante antigo")?,
        statement_reason: old.encrypt_string("Motivo prestação antigo")?,
        receipt_reason: old.encrypt_string("Motivo recibo antigo")?,
        bank: old.encrypt_string("pix-antigo@example.test")?,
    })
}

async fn write_previous_key_values(firm_id: i64, p: &Protected, rev: (i64, i64), old: Old) -> laravel::Result<()> {
    db::transaction(async |tx| {
        tx.query("SET LOCAL actaz.client_fund_key_rotation='on'")
            .statement()
            .await?;
        tx.query("UPDATE client_fund_receipts SET description_encrypted=$1 WHERE firm_id=$2 AND id=$3")
            .bind(old.receipt)
            .bind(firm_id)
            .bind(p.receipt)
            .update()
            .await?;
        tx.query("UPDATE fee_retention_authorizations SET clause_encrypted=$1 WHERE firm_id=$2 AND id=$3")
            .bind(old.clause)
            .bind(firm_id)
            .bind(p.authorization)
            .update()
            .await?;
        tx.query("UPDATE fee_retention_authorizations SET document_reference_encrypted=$1 WHERE firm_id=$2 AND id=$3")
            .bind(old.document_reference).bind(firm_id).bind(p.authorization).update().await?;
        tx.query("UPDATE client_fund_statements SET tax_description_encrypted=$1,proof_reference_encrypted=$2 WHERE firm_id=$3 AND id=$4")
            .bind(old.tax)
            .bind(old.proof_reference)
            .bind(firm_id)
            .bind(p.statement)
            .update()
            .await?;
        tx.query("UPDATE client_fund_statement_reversals SET reason_encrypted=$1 WHERE firm_id=$2 AND id=$3")
            .bind(old.statement_reason).bind(firm_id).bind(rev.0).update().await?;
        tx.query("UPDATE client_fund_receipt_reversals SET reason_encrypted=$1 WHERE firm_id=$2 AND id=$3")
            .bind(old.receipt_reason).bind(firm_id).bind(rev.1).update().await?;
        tx.query("UPDATE client_fund_bank_details SET details_encrypted=$1 WHERE firm_id=$2 AND contact_id=$3")
            .bind(old.bank)
            .bind(firm_id)
            .bind(p.contact)
            .update()
            .await?;
        Ok(())
    })
    .await
}

async fn rotated_bank_details(firm_id: i64, contact_id: i64) -> laravel::Result<Encrypted<String>> {
    let details = query!(
        "SELECT details_encrypted FROM client_fund_bank_details WHERE firm_id={firm_id} AND contact_id={contact_id}"
    )
    .scalar::<Encrypted<String>>()
    .await?
    .unwrap();
    Ok(details)
}

async fn rotated_fund_fields(firm_id: i64, p: &Protected) -> laravel::Result<Vec<Encrypted<String>>> {
    let rotated_receipt =
        query!("SELECT description_encrypted FROM client_fund_receipts WHERE firm_id={firm_id} AND id={p.receipt}")
            .scalar::<Encrypted<String>>()
            .await?
            .unwrap();
    let rotated_clause = query!(
        "SELECT clause_encrypted FROM fee_retention_authorizations WHERE firm_id={firm_id} AND id={p.authorization}"
    )
    .scalar::<Encrypted<String>>()
    .await?
    .unwrap();
    let rotated_document_reference = query!("SELECT document_reference_encrypted FROM fee_retention_authorizations WHERE firm_id={firm_id} AND id={p.authorization}")
        .scalar::<Encrypted<String>>().await?.unwrap();
    let rotated_tax = query!(
        "SELECT tax_description_encrypted FROM client_fund_statements WHERE firm_id={firm_id} AND id={p.statement}"
    )
    .scalar::<Encrypted<String>>()
    .await?
    .unwrap();
    let rotated_proof_reference = query!(
        "SELECT proof_reference_encrypted FROM client_fund_statements WHERE firm_id={firm_id} AND id={p.statement}"
    )
    .scalar::<Encrypted<String>>()
    .await?
    .unwrap();
    let rotated_bank = rotated_bank_details(firm_id, p.contact).await?;
    Ok(vec![
        rotated_receipt,
        rotated_clause,
        rotated_document_reference,
        rotated_tax,
        rotated_proof_reference,
        rotated_bank,
    ])
}

async fn rotated_reversal_reasons(firm_id: i64, rev: (i64, i64)) -> laravel::Result<Vec<Encrypted<String>>> {
    let (statement_reversal_id, receipt_reversal_id) = rev;
    let rotated_statement_reason = query!("SELECT reason_encrypted FROM client_fund_statement_reversals WHERE firm_id={firm_id} AND id={statement_reversal_id}")
        .scalar::<Encrypted<String>>().await?.unwrap();
    let rotated_receipt_reason = query!("SELECT reason_encrypted FROM client_fund_receipt_reversals WHERE firm_id={firm_id} AND id={receipt_reversal_id}")
        .scalar::<Encrypted<String>>().await?.unwrap();
    Ok(vec![rotated_statement_reason, rotated_receipt_reason])
}

#[laravel::test(app = app_with_previous_key)]
async fn client_fund_encrypted_fields_rotate_from_previous_key(_: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let p = seed_protected(firm.id, &admin, member_id).await?;
    let reversal_ids = reverse_protected(firm.id, &admin, member_id, p.statement, p.second_receipt).await?;
    write_previous_key_values(firm.id, &p, reversal_ids, previous_key_values()?).await?;
    assert_eq!(client_funds::rotate_encrypted_fields().await?, 8);
    let mut rotated = rotated_fund_fields(firm.id, &p).await?;
    rotated.extend(rotated_reversal_reasons(firm.id, reversal_ids).await?);
    for (value, expected) in rotated.into_iter().zip([
        "Descrição antiga",
        "Cláusula antiga",
        "Contrato antigo",
        "Tributo antigo",
        "Comprovante antigo",
        "pix-antigo@example.test",
        "Motivo prestação antigo",
        "Motivo recibo antigo",
    ]) {
        assert_eq!(value.as_str(), expected);
        assert!(!value.uses_previous_key());
    }
    Ok(())
}
