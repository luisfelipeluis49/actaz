//! The bank account and PIX key that invoices tell the client to pay into (#519, ADR 0099).
use std::collections::BTreeMap;

use laravel::crypt::{self, Encrypted};
use laravel::db::{self, Transaction};
use serde::Serialize;
use serde_json::json;

use super::{AuditEvent, audit_tx, invalid_field, lock_firm_update_tx};
use crate::support::pix_key::{display_pix_key, parse_pix_key, pix_key_kind};

pub struct ReceivingInput<'a> {
    pub bank_code: Option<&'a str>,
    pub branch: Option<&'a str>,
    /// `None` keeps the stored one, whose digits never leave the server for a form.
    pub account_number: Option<&'a str>,
    /// As typed; `None` takes it away.
    pub pix_key: Option<&'a str>,
    pub shown_on_invoices: bool,
}

/// What an invoice prints.
#[derive(Debug, Clone, Serialize)]
pub struct ReceivingAccount {
    pub bank_code: Option<String>,
    pub branch: Option<String>,
    pub account_number: Option<String>,
    pub pix_key: Option<String>,
    pub pix_key_kind: Option<&'static str>,
}

type StoredReceiving = (
    Option<String>,
    Option<String>,
    Option<Encrypted<String>>,
    Option<Encrypted<String>>,
);

/// Whether the chosen account can be on an invoice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReceivingState {
    Ready,
    /// The firm did not choose an account.
    NotChosen,
    /// Money of clients that the firm has not passed on came into the account, so no invoice shows it.
    HoldsClientMoney,
}

/// The account that the firm chose for its invoices. There is at most one, and none while it holds money of clients.
pub async fn receiving_account(firm_id: i64) -> laravel::Result<Option<ReceivingAccount>> {
    if receiving_state(firm_id).await? != ReceivingState::Ready {
        return Ok(None);
    }
    let stored = db::query!(
        "SELECT NULLIF(bank_code,''),NULLIF(branch,''),account_number_encrypted,pix_key_encrypted FROM finance_accounts
         WHERE firm_id={firm_id} AND shown_on_invoices"
    )
    .select_one_as::<StoredReceiving>()
    .await?;
    let Some((bank_code, branch, account_number, pix_key)) = stored else {
        return Ok(None);
    };
    // Half of a bank account helps nobody to pay.
    let complete = bank_code.is_some() && branch.is_some() && account_number.is_some();
    let pix_key = pix_key.as_ref().map(|key| key.as_str());
    Ok(Some(ReceivingAccount {
        bank_code: bank_code.filter(|_| complete),
        branch: branch.filter(|_| complete),
        account_number: account_number
            .filter(|_| complete)
            .map(|number| number.as_str().to_owned()),
        pix_key: pix_key.map(display_pix_key),
        pix_key_kind: pix_key.map(pix_key_kind),
    }))
}

pub async fn receiving_state(firm_id: i64) -> laravel::Result<ReceivingState> {
    let chosen = db::query!("SELECT id FROM finance_accounts WHERE firm_id={firm_id} AND shown_on_invoices")
        .scalar::<i64>()
        .await?;
    let Some(account_id) = chosen else {
        return Ok(ReceivingState::NotChosen);
    };
    if db::transaction(async |tx| holds_client_money_tx(tx, firm_id, account_id).await).await? {
        return Ok(ReceivingState::HoldsClientMoney);
    }
    Ok(ReceivingState::Ready)
}

/// Whether an account has a receipt of clients' money that no statement has passed on in full. The amounts are those of
/// `client_funds::client_fund_subledger`.
async fn holds_client_money_tx(tx: &mut Transaction<'_>, firm_id: i64, account_id: i64) -> laravel::Result<bool> {
    let held = tx
        .query(
            "SELECT EXISTS (SELECT 1 FROM client_fund_receipts r
             WHERE r.firm_id=$1 AND r.account_id=$2 AND NOT EXISTS (
                 SELECT 1 FROM client_fund_receipt_reversals rr WHERE rr.firm_id=r.firm_id AND rr.receipt_id=r.id)
               AND r.gross_cents > COALESCE((SELECT sum(i.gross_cents) FROM client_fund_statement_items i
                 WHERE i.firm_id=r.firm_id AND i.receipt_id=r.id AND NOT EXISTS (
                   SELECT 1 FROM client_fund_statement_reversals sr
                   WHERE sr.firm_id=i.firm_id AND sr.statement_id=i.statement_id)),0))",
        )
        .bind(firm_id)
        .bind(account_id)
        .scalar::<bool>()
        .await?;
    Ok(held == Some(true))
}

/// The PIX key of each account that has one, for who may change it.
pub async fn pix_keys(firm_id: i64) -> laravel::Result<BTreeMap<i64, String>> {
    let rows = db::query!(
        "SELECT id,pix_key_encrypted FROM finance_accounts WHERE firm_id={firm_id} AND pix_key_encrypted IS NOT NULL"
    )
    .select_as::<(i64, Encrypted<String>)>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, key)| (id, display_pix_key(key.as_str())))
        .collect())
}

/// Saves how clients pay into an account. Choosing it for the invoices takes the place of the one chosen before.
pub async fn set_receiving(
    firm_id: i64,
    account_id: i64,
    input: ReceivingInput<'_>,
    actor_id: i64,
) -> laravel::Result<()> {
    let pix_key = input.pix_key.map(read_pix_key).transpose()?;
    db::transaction(async |tx| {
        lock_firm_update_tx(tx, firm_id).await?;
        let has_number = bank_account_tx(tx, firm_id, account_id).await? || input.account_number.is_some();
        let has_bank = has_number && input.bank_code.is_some() && input.branch.is_some();
        if input.shown_on_invoices {
            ensure_no_client_money_tx(tx, firm_id, account_id).await?;
        }
        ensure_payable(&input, pix_key.is_some() || has_bank)?;
        store_receiving_tx(tx, (firm_id, account_id), &input, pix_key.as_deref()).await?;
        audit_tx(
            tx,
            AuditEvent {
                firm_id,
                user_id: actor_id,
                action: "finance.account.receiving_changed",
                subject_type: "FinanceAccount",
                subject_id: Some(account_id),
                subject_key: None,
                metadata: json!({"shown_on_invoices":input.shown_on_invoices,"has_pix_key":pix_key.is_some(),
                    "number_changed":input.account_number.is_some()}),
            },
        )
        .await
    })
    .await
}

fn read_pix_key(typed: &str) -> laravel::Result<String> {
    parse_pix_key(typed).ok_or_else(|| {
        invalid_field(
            "pix_key",
            "Informe uma chave PIX válida: CPF, CNPJ, e-mail, telefone com +55 ou chave aleatória.",
        )
    })
}

fn ensure_payable(input: &ReceivingInput<'_>, payable: bool) -> laravel::Result<()> {
    if !input.shown_on_invoices || payable {
        return Ok(());
    }
    Err(invalid_field(
        "shown_on_invoices",
        "Informe a chave PIX, ou o banco, a agência e a conta, para o cliente saber como pagar.",
    ))
}

async fn ensure_no_client_money_tx(tx: &mut Transaction<'_>, firm_id: i64, account_id: i64) -> laravel::Result<()> {
    if !holds_client_money_tx(tx, firm_id, account_id).await? {
        return Ok(());
    }
    Err(invalid_field(
        "shown_on_invoices",
        "Há dinheiro de clientes nesta conta que ainda não foi repassado. Repasse ou escolha outra conta.",
    ))
}

/// Whether the account has a number. An account that holds the money of others is never shown to a client.
async fn bank_account_tx(tx: &mut Transaction<'_>, firm_id: i64, account_id: i64) -> laravel::Result<bool> {
    let (kind, active, has_number) = tx
        .query(
            "SELECT kind,active,account_number_encrypted IS NOT NULL FROM finance_accounts
             WHERE firm_id=$1 AND id=$2 FOR UPDATE",
        )
        .bind(firm_id)
        .bind(account_id)
        .select_one_as::<(String, bool, bool)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if kind != "banco" || !active {
        return Err(invalid_field(
            "shown_on_invoices",
            "Só uma conta bancária ativa do escritório pode aparecer nas faturas.",
        ));
    }
    Ok(has_number)
}

async fn store_receiving_tx(
    tx: &mut Transaction<'_>,
    (firm_id, account_id): (i64, i64),
    input: &ReceivingInput<'_>,
    pix_key: Option<&str>,
) -> laravel::Result<()> {
    if input.shown_on_invoices {
        tx.query(
            "UPDATE finance_accounts SET shown_on_invoices=false WHERE firm_id=$1 AND id<>$2 AND shown_on_invoices",
        )
        .bind(firm_id)
        .bind(account_id)
        .update()
        .await?;
    }
    tx.query(
        "UPDATE finance_accounts SET bank_code=$3,branch=$4,pix_key_encrypted=$5,shown_on_invoices=$6,updated_at=now(),
           account_number_last4=CASE WHEN $7::text IS NULL THEN account_number_last4 ELSE $8 END,
           account_number_encrypted=COALESCE($7,account_number_encrypted)
         WHERE firm_id=$1 AND id=$2",
    )
    .bind(firm_id)
    .bind(account_id)
    .bind(input.bank_code)
    .bind(input.branch)
    .bind(pix_key.map(crypt::encrypt_string).transpose()?)
    .bind(input.shown_on_invoices)
    .bind(input.account_number.map(crypt::encrypt_string).transpose()?)
    .bind(super::account_last4(input.account_number))
    .update()
    .await?;
    Ok(())
}
