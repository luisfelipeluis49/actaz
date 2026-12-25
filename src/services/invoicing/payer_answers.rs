//! Who pays a draft invoice, answered on the draft itself (#479, ADR 0039). The note asks the same questions later.

use laravel::db::{self, Transaction};

use super::drafts::load_client_state_tx;
use super::{field_error, lock_firm, member_id};
use crate::services::client_documents::{self, ClientDocument, Writer};
use crate::services::nfse::{self, ClientDetails};

const STALE: &str = "Os dados deste cliente mudaram depois que você abriu esta página. Recarregue a página, confira o CNPJ e quem paga, e salve de novo.";

const NO_CNPJ: &str = "Informe o CNPJ do cliente. A resposta vale para esse CNPJ.";

pub struct PayerAnswersInput<'a> {
    /// Empty keeps the stored one.
    pub cnpj: Option<&'a str>,
    /// See `ClientDetails::set_payer`.
    pub payer: &'a str,
    pub csll_agreement: Option<bool>,
    /// The revision of the client's data that the page showed; `None` when there was none.
    pub revision: Option<&'a str>,
}

/// Saves who pays, for the CNPJ that the page showed or that comes with the answer. Another CNPJ starts without the old
/// answers.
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
    let typed = input.cnpj.map(str::trim).filter(|cnpj| !cnpj.is_empty());
    let cnpj = typed.map(|cnpj| ClientDocument::of_kind("cnpj", cnpj)).transpose()?;
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        let (_, anonymized) = load_client_state_tx(tx, firm_id, client_id).await?;
        if anonymized {
            return Err(laravel::abort(404));
        }
        let has_cnpj = shown_document_tx(tx, firm_id, client_id, input.revision).await?;
        match &cnpj {
            Some(cnpj) => save_cnpj_tx(tx, (firm_id, client_id), cnpj, actor_id).await?,
            None if has_cnpj => {}
            None => return Err(field_error("document", NO_CNPJ)),
        }
        nfse::update_client_details_tx(tx, firm_id, client_id, &details).await
    })
    .await?;
    nfse::record_client_update(firm_id, client_id, actor_id, &details).await
}

async fn save_cnpj_tx(
    tx: &mut Transaction<'_>,
    ids: (i64, i64),
    cnpj: &ClientDocument,
    actor_id: i64,
) -> laravel::Result<()> {
    let writer = Writer {
        member_id: Some(member_id(tx, ids.0, actor_id).await?),
        user_id: Some(actor_id),
    };
    client_documents::save_tx(tx, ids, cnpj, writer).await
}

/// Whether the client has a CNPJ. An answer is about the number on the page, so it is refused when somebody has saved
/// other data of this client since then.
async fn shown_document_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    client_id: i64,
    shown: Option<&str>,
) -> laravel::Result<bool> {
    let stored = tx
        .query(
            "SELECT document_kind='cnpj',updated_at::text FROM finance_contact_documents
             WHERE firm_id=$1 AND contact_id=$2 FOR UPDATE",
        )
        .bind(firm_id)
        .bind(client_id)
        .select_one_as::<(bool, String)>()
        .await?;
    let revision = stored.as_ref().map(|(_, revision)| revision.as_str());
    if revision != shown.filter(|shown| !shown.is_empty()) {
        return Err(field_error("payer", STALE));
    }
    Ok(stored.is_some_and(|(has_cnpj, _)| has_cnpj))
}
