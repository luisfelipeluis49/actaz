use super::*;

pub async fn create_statement(firm_id: i64, input: NewStatement<'_>) -> laravel::Result<i64> {
    create_statement_with_basis(firm_id, input, None, &[], false).await
}

pub async fn create_statement_with_fee_titles(
    firm_id: i64,
    input: NewStatement<'_>,
    fee_title_ids: &[i64],
) -> laravel::Result<i64> {
    create_statement_with_basis(firm_id, input, None, fee_title_ids, false).await
}

pub async fn create_statement_confirmed_free_standing(
    firm_id: i64,
    input: NewStatement<'_>,
    confirmed: bool,
) -> laravel::Result<i64> {
    create_statement_with_basis(firm_id, input, None, &[], confirmed).await
}

pub async fn create_statement_with_case_fee_agreement(
    firm_id: i64,
    agreement_id: i64,
    input: NewStatement<'_>,
) -> laravel::Result<i64> {
    create_statement_with_case_fee_agreement_and_titles(firm_id, agreement_id, input, &[], false).await
}

pub async fn create_statement_with_case_fee_agreement_and_titles(
    firm_id: i64,
    agreement_id: i64,
    input: NewStatement<'_>,
    fee_title_ids: &[i64],
    confirm_free_standing_fee_retention: bool,
) -> laravel::Result<i64> {
    let has_clause = case_fees::retention_clause(firm_id, agreement_id)
        .await?
        .is_some_and(|clause| !clause.trim().is_empty());
    if !has_clause {
        return Err(field_error(
            "case_fee_agreement_id",
            "O acordo não contém uma cláusula de retenção válida.",
        ));
    }
    create_statement_with_basis(
        firm_id,
        input,
        Some(agreement_id),
        fee_title_ids,
        confirm_free_standing_fee_retention,
    )
    .await
}

pub(super) async fn create_statement_with_basis(
    firm_id: i64,
    input: NewStatement<'_>,
    retention_agreement_id: Option<i64>,
    fee_title_ids: &[i64],
    confirm_free_standing_fee_retention: bool,
) -> laravel::Result<i64> {
    validate_statement_input(&input, retention_agreement_id)?;
    let receipt_ids = unique_ids(
        input.receipt_ids,
        "receipt_ids",
        "Não repita recibos na mesma prestação de contas.",
    )?;
    let expense_ids = unique_ids(
        input.expense_ids,
        "expense_ids",
        "Não repita despesas na mesma prestação de contas.",
    )?;
    let fee_title_ids = unique_ids(fee_title_ids, "fee_title_ids", "Não repita títulos na retenção.")?;
    let tax_description = input
        .tax_description
        .map(str::trim)
        .map(crypt::encrypt_string)
        .transpose()?;
    let proof_reference = crypt::encrypt_string(input.proof_reference.trim())?;
    let statement = Statement {
        firm_id,
        input: &input,
        retention_agreement_id,
        confirm_free_standing_fee_retention,
        receipt_ids,
        expense_ids,
        fee_title_ids,
        proof_reference,
        tax_description,
    };
    db::transaction(async |tx| statement.create_tx(tx).await).await
}

fn validate_statement_input(input: &NewStatement<'_>, retention_agreement_id: Option<i64>) -> laravel::Result<()> {
    if input.authorization_id.is_some() && retention_agreement_id.is_some() {
        return Err(field_error(
            "authorization_id",
            "Escolha uma única base para a retenção de honorários.",
        ));
    }
    if input.receipt_ids.is_empty()
        || input.receipt_ids.len() > 250
        || input.fee_cents < 0
        || input.tax_cents < 0
        || input.proof_reference.trim().is_empty()
        || input.proof_reference.chars().count() > 120
        || input.transferred_on.parse::<Date>().is_err()
        || input
            .tax_description
            .is_some_and(|text| text.trim().is_empty() || text.chars().count() > 160)
    {
        return Err(field_error("statement", "Confira os dados da prestação de contas."));
    }
    Ok(())
}

/// Sorted ids; repeating one is an error on `field`.
fn unique_ids(ids: &[i64], field: &str, message: &str) -> laravel::Result<Vec<i64>> {
    let mut unique = ids.to_vec();
    unique.sort_unstable();
    unique.dedup();
    if unique.len() != ids.len() {
        return Err(field_error(field, message));
    }
    Ok(unique)
}
