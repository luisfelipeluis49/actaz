//! Who pays a draft invoice, answered on the draft itself (#479, ADR 0039). The note asks the same questions later.

use laravel::db;

use super::drafts::load_client_state_tx;
use super::{field_error, lock_firm, member_id};
use crate::services::nfse::{self, ClientDetails};
use crate::services::payments;

pub struct PayerAnswersInput<'a> {
    /// Empty keeps the stored one.
    pub cnpj: Option<&'a str>,
    /// See `ClientDetails::set_payer`.
    pub payer: &'a str,
    pub csll_agreement: Option<bool>,
}

/// Saves who pays, for the client's CNPJ. Another CNPJ starts without the old answers.
pub async fn set_payer_answers(
    firm_id: i64,
    client_id: i64,
    input: PayerAnswersInput<'_>,
    actor_id: i64,
) -> laravel::Result<()> {
    let mut details = ClientDetails::default();
    details.set_payer(Some(input.payer), input.csll_agreement)?;
    if details.public_body_level.is_none() {
        return Err(field_error("payer", "Escolha quem paga esta fatura."));
    }
    let cnpj = input.cnpj.map(str::trim).filter(|cnpj| !cnpj.is_empty());
    let (member, has_cnpj) = db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        let (_, anonymized) = load_client_state_tx(tx, firm_id, client_id).await?;
        if anonymized {
            return Err(laravel::abort(404));
        }
        let kind = tx
            .query("SELECT document_kind FROM finance_contact_documents WHERE firm_id=$1 AND contact_id=$2")
            .bind(firm_id)
            .bind(client_id)
            .scalar::<String>()
            .await?;
        let member = member_id(tx, firm_id, actor_id).await?;
        Ok((member, kind.as_deref() == Some("cnpj")))
    })
    .await?;
    match cnpj {
        Some(cnpj) => payments::save_payer_document(firm_id, client_id, "cnpj", cnpj, member, actor_id).await?,
        None if has_cnpj => {}
        None => {
            return Err(field_error(
                "document",
                "Informe o CNPJ do cliente. A resposta vale para esse CNPJ.",
            ));
        }
    }
    nfse::save_client_details(firm_id, client_id, actor_id, details).await
}
