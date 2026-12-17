use super::*;

#[laravel::test(app = app_with_previous_key)]
async fn client_fund_encrypted_fields_rotate_from_previous_key(_: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let contact = client(firm.id, "Cliente com campos criptografados").await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia").await?;
    let office = account(firm.id, &admin, "banco", "Sociedade").await?;
    let receipt_id = receipt(firm.id, &admin, member_id, contact, holding, None, "2027-05-10", 5_000).await?;
    let second_receipt_id = receipt(firm.id, &admin, member_id, contact, holding, None, "2027-05-11", 1_000).await?;
    let authorization = client_funds::create_fee_authorization(
        firm.id,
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
    client_funds::set_bank_details(firm.id, contact, "pix-protegido@example.test", admin.id).await?;
    let statement_id = client_funds::create_statement(
        firm.id,
        client_funds::NewStatement {
            receipt_ids: &[receipt_id],
            fee_cents: 0,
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
    client_funds::reverse_statement(
        firm.id,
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
        firm.id,
        second_receipt_id,
        client_funds::NewReversal {
            reversed_on: "2027-05-20",
            reason: "Estorno de recibo",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let old = Encrypter::new(OLD_KEY, Cipher::Aes256Cbc)?;
    let old_receipt = old.encrypt_string("Descrição antiga")?;
    let old_clause = old.encrypt_string("Cláusula antiga")?;
    let old_document_reference = old.encrypt_string("Contrato antigo")?;
    let old_tax = old.encrypt_string("Tributo antigo")?;
    let old_proof_reference = old.encrypt_string("Comprovante antigo")?;
    let old_statement_reason = old.encrypt_string("Motivo prestação antigo")?;
    let old_receipt_reason = old.encrypt_string("Motivo recibo antigo")?;
    let old_bank = old.encrypt_string("pix-antigo@example.test")?;
    let statement_reversal_id = query!(
        "SELECT id FROM client_fund_statement_reversals WHERE firm_id={firm.id} AND statement_id={statement_id}"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let receipt_reversal_id = query!(
        "SELECT id FROM client_fund_receipt_reversals WHERE firm_id={firm.id} AND receipt_id={second_receipt_id}"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    db::transaction(async |tx| {
        tx.query("SET LOCAL actaz.client_fund_key_rotation='on'")
            .statement()
            .await?;
        tx.query("UPDATE client_fund_receipts SET description_encrypted=$1 WHERE firm_id=$2 AND id=$3")
            .bind(old_receipt)
            .bind(firm.id)
            .bind(receipt_id)
            .update()
            .await?;
        tx.query("UPDATE fee_retention_authorizations SET clause_encrypted=$1 WHERE firm_id=$2 AND id=$3")
            .bind(old_clause)
            .bind(firm.id)
            .bind(authorization)
            .update()
            .await?;
        tx.query("UPDATE fee_retention_authorizations SET document_reference_encrypted=$1 WHERE firm_id=$2 AND id=$3")
            .bind(old_document_reference).bind(firm.id).bind(authorization).update().await?;
        tx.query("UPDATE client_fund_statements SET tax_description_encrypted=$1,proof_reference_encrypted=$2 WHERE firm_id=$3 AND id=$4")
            .bind(old_tax)
            .bind(old_proof_reference)
            .bind(firm.id)
            .bind(statement_id)
            .update()
            .await?;
        tx.query("UPDATE client_fund_statement_reversals SET reason_encrypted=$1 WHERE firm_id=$2 AND id=$3")
            .bind(old_statement_reason).bind(firm.id).bind(statement_reversal_id).update().await?;
        tx.query("UPDATE client_fund_receipt_reversals SET reason_encrypted=$1 WHERE firm_id=$2 AND id=$3")
            .bind(old_receipt_reason).bind(firm.id).bind(receipt_reversal_id).update().await?;
        tx.query("UPDATE client_fund_bank_details SET details_encrypted=$1 WHERE firm_id=$2 AND contact_id=$3")
            .bind(old_bank)
            .bind(firm.id)
            .bind(contact)
            .update()
            .await?;
        Ok(())
    })
    .await?;
    assert_eq!(client_funds::rotate_encrypted_fields().await?, 8);
    let rotated_receipt =
        query!("SELECT description_encrypted FROM client_fund_receipts WHERE firm_id={firm.id} AND id={receipt_id}")
            .scalar::<Encrypted<String>>()
            .await?
            .unwrap();
    let rotated_clause = query!(
        "SELECT clause_encrypted FROM fee_retention_authorizations WHERE firm_id={firm.id} AND id={authorization}"
    )
    .scalar::<Encrypted<String>>()
    .await?
    .unwrap();
    let rotated_document_reference = query!("SELECT document_reference_encrypted FROM fee_retention_authorizations WHERE firm_id={firm.id} AND id={authorization}")
        .scalar::<Encrypted<String>>().await?.unwrap();
    let rotated_tax = query!(
        "SELECT tax_description_encrypted FROM client_fund_statements WHERE firm_id={firm.id} AND id={statement_id}"
    )
    .scalar::<Encrypted<String>>()
    .await?
    .unwrap();
    let rotated_proof_reference = query!(
        "SELECT proof_reference_encrypted FROM client_fund_statements WHERE firm_id={firm.id} AND id={statement_id}"
    )
    .scalar::<Encrypted<String>>()
    .await?
    .unwrap();
    let rotated_statement_reason = query!("SELECT reason_encrypted FROM client_fund_statement_reversals WHERE firm_id={firm.id} AND id={statement_reversal_id}")
        .scalar::<Encrypted<String>>().await?.unwrap();
    let rotated_receipt_reason = query!("SELECT reason_encrypted FROM client_fund_receipt_reversals WHERE firm_id={firm.id} AND id={receipt_reversal_id}")
        .scalar::<Encrypted<String>>().await?.unwrap();
    let rotated_bank = query!(
        "SELECT details_encrypted FROM client_fund_bank_details WHERE firm_id={firm.id} AND contact_id={contact}"
    )
    .scalar::<Encrypted<String>>()
    .await?
    .unwrap();
    for (value, expected) in [
        (rotated_receipt, "Descrição antiga"),
        (rotated_clause, "Cláusula antiga"),
        (rotated_document_reference, "Contrato antigo"),
        (rotated_tax, "Tributo antigo"),
        (rotated_proof_reference, "Comprovante antigo"),
        (rotated_statement_reason, "Motivo prestação antigo"),
        (rotated_receipt_reason, "Motivo recibo antigo"),
        (rotated_bank, "pix-antigo@example.test"),
    ] {
        assert_eq!(value.as_str(), expected);
        assert!(!value.uses_previous_key());
    }
    Ok(())
}
