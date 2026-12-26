use laravel::crypt;
use laravel::db::Transaction;
use serde_json::json;

use crate::services::client_documents::readable;
use crate::support::lenient_encrypted::LenientEncrypted;

use super::{Connection, Credentials, NewCharge, Payer, audit, credentials, lock_firm_share_tx, validation_error};

const UNREADABLE_PAYER: &str =
    "Os dados do pagador guardados nesta cobrança estão ilegíveis. Cancele a cobrança e gere outra.";

/// What the caller asked for; `amount_cents` defaults to the title's open balance.
pub(super) struct ChargeRequest<'a> {
    pub(super) firm_id: i64,
    pub(super) title_id: i64,
    pub(super) kind: &'a str,
    pub(super) amount_cents: Option<i64>,
    pub(super) due_on: &'a str,
    pub(super) audit_user_id: i64,
}

/// The charge row after the local transaction, ready to be sent to the provider.
pub(super) struct Prepared {
    pub(super) connection: Connection,
    pub(super) credentials: Credentials,
    pub(super) charge_id: i64,
    pub(super) external_reference: String,
    pub(super) provider_charge_id: Option<String>,
    pub(super) status: String,
    pub(super) cancellation_error: Option<String>,
    pub(super) input: NewCharge,
}

impl Prepared {
    /// A charge the provider already knows whose cancellation or reconciliation is in progress.
    pub(super) fn is_settling(&self) -> bool {
        matches!(self.status.as_str(), "cancelamento_pendente" | "requer_conciliacao")
            && self.provider_charge_id.is_some()
    }

    /// Whether a missing remote charge may be created now.
    pub(super) fn is_creatable(&self) -> bool {
        matches!(
            self.status.as_str(),
            "criando" | "aguardando_dados" | "pendente" | "confirmado" | "erro"
        ) && self.cancellation_error.is_none()
    }
}

/// A receivable title with the client contact it bills.
struct ChargeTitle {
    amount_cents: i64,
    competence_month: String,
    contact_id: i64,
    contact_name: String,
    contributions_not_calculated: bool,
}

/// The title's late-payment terms, snapshotted on the charge.
struct ChargeTerms {
    multa_bps: i32,
    encargos_mode: String,
    interest_monthly_bps: i32,
}

/// Everything validated for a new charge attempt.
struct Draft<'a> {
    request: &'a ChargeRequest<'a>,
    title: ChargeTitle,
    document: String,
    amount_cents: i64,
    description: String,
    terms: ChargeTerms,
}

/// A charge attempt already stored for the title (`finance_charges` row).
struct StoredCharge {
    id: i64,
    external_reference: Option<String>,
    provider_charge_id: Option<String>,
    status: String,
    kind: String,
    amount_cents: i64,
    due_on: String,
    payer_name: LenientEncrypted<String>,
    payer_document: LenientEncrypted<String>,
    multa_bps: i32,
    interest_monthly_bps: i32,
    cancellation_error: Option<String>,
}

/// The charge row and snapshot values the provider call will use.
struct ChargeState {
    id: i64,
    provider_charge_id: Option<String>,
    external_reference: String,
    status: String,
    cancellation_error: Option<String>,
    payer: Payer,
    multa_bps: i32,
    interest_monthly_bps: i32,
}

pub(super) async fn prepare_charge_tx(
    tx: &mut Transaction<'_>,
    request: &ChargeRequest<'_>,
) -> laravel::Result<Prepared> {
    let firm_id = request.firm_id;
    lock_firm_share_tx(tx, firm_id).await?;
    let connection = tx.query("SELECT id,public_id::text AS public_id,firm_id,provider,environment,credentials_encrypted,webhook_token_encrypted,settlement_account_id,provider_account_id,credential_version,status FROM payment_provider_connections WHERE firm_id=$1 AND status='active' FOR SHARE")
        .bind(firm_id).select_one_as::<Connection>().await?.ok_or_else(|| laravel::abort(404))?;
    let credentials = credentials(&connection)?;
    let draft = load_draft_tx(tx, request, &connection).await?;
    let state = match stored_charge_tx(tx, firm_id, connection.id, request.title_id).await? {
        Some(stored) => draft.reuse(stored)?,
        None => insert_charge_tx(tx, &draft, &connection).await?,
    };
    save_payer_tx(tx, firm_id, draft.title.contact_id, &state).await?;
    let input = NewCharge {
        local_charge_id: state.id,
        external_reference: state.external_reference.clone(),
        title_id: request.title_id,
        amount_cents: draft.amount_cents,
        due_on: request.due_on.to_owned(),
        kind: request.kind.to_owned(),
        description: draft.description,
        multa_bps: state.multa_bps,
        interest_monthly_bps: state.interest_monthly_bps,
        payer: state.payer,
    };
    Ok(Prepared {
        connection,
        credentials,
        charge_id: state.id,
        external_reference: state.external_reference,
        provider_charge_id: state.provider_charge_id,
        status: state.status,
        cancellation_error: state.cancellation_error,
        input,
    })
}

async fn load_draft_tx<'a>(
    tx: &mut Transaction<'_>,
    request: &'a ChargeRequest<'a>,
    connection: &Connection,
) -> laravel::Result<Draft<'a>> {
    let firm_id = request.firm_id;
    let title = load_chargeable_title_tx(tx, request, connection).await?;
    let document = contact_document_tx(tx, firm_id, title.contact_id).await?;
    let remaining = remaining_cents_tx(tx, firm_id, request.title_id, title.amount_cents).await?;
    let amount_cents = request.amount_cents.unwrap_or(remaining);
    if amount_cents <= 0 || amount_cents > remaining {
        return validation_error(
            "amount_brl",
            "O valor deve ser positivo e não pode exceder o saldo do título.",
        );
    }
    let suffix = if title.contributions_not_calculated {
        " — Retenção de PIS/COFINS/CSLL não calculada"
    } else {
        ""
    };
    let description = format!(
        "Honorários advocatícios — Título nº {} — Ref. {}/{}{suffix}",
        request.title_id,
        &title.competence_month[5..7],
        &title.competence_month[0..4]
    );
    let terms = title_charge_terms_tx(tx, firm_id, request.title_id).await?;
    Ok(Draft {
        request,
        title,
        document,
        amount_cents,
        description,
        terms,
    })
}

type TitleRow = (
    i64,
    String,
    String,
    String,
    String,
    Option<i64>,
    Option<String>,
    Option<String>,
    bool,
);

/// Loads and locks the title; it must be an open receivable linked to a client contact.
async fn load_chargeable_title_tx(
    tx: &mut Transaction<'_>,
    request: &ChargeRequest<'_>,
    connection: &Connection,
) -> laravel::Result<ChargeTitle> {
    let title = fetch_title_for_charge_tx(tx, request.firm_id, request.title_id).await?;
    if title.2 != "receber" || !matches!(title.1.as_str(), "aberto" | "parcial") {
        return validation_error(
            "title_id",
            "A cobrança só pode ser criada para um título a receber em aberto ou parcial.",
        );
    }
    ensure_boleto_released_tx(tx, request, connection).await?;
    let Some(contact_id) = title.5 else {
        return validation_error("title_id", "Este título precisa estar vinculado a um contato cliente.");
    };
    let Some(contact_name) = title.6 else {
        return Err(laravel::abort(404));
    };
    if title.7.as_deref() != Some("client") {
        return validation_error(
            "title_id",
            "Vincule o título a um contato cliente antes de gerar a cobrança.",
        );
    }
    Ok(ChargeTitle {
        amount_cents: title.0,
        competence_month: title.4,
        contact_id,
        contact_name,
        contributions_not_calculated: title.8,
    })
}

async fn fetch_title_for_charge_tx(tx: &mut Transaction<'_>, firm_id: i64, title_id: i64) -> laravel::Result<TitleRow> {
    tx.query(
        "SELECT t.amount_cents,t.status,t.kind,t.due_on::text,t.competence_month::text,l.contact_id,c.name,c.contact_type,
         EXISTS (SELECT 1 FROM invoices i WHERE i.firm_id=t.firm_id AND i.receivable_title_id=t.id AND NOT i.contributions_calculated AND i.typed_withheld_cents IS NULL)
         FROM finance_titles t LEFT JOIN finance_title_links l ON l.firm_id=t.firm_id AND l.title_id=t.id
         LEFT JOIN contacts c ON c.firm_id=l.firm_id AND c.id=l.contact_id WHERE t.firm_id=$1 AND t.id=$2 FOR UPDATE OF t",
    )
    .bind(firm_id)
    .bind(title_id)
    .select_one_as::<TitleRow>()
    .await?
    .ok_or_else(|| laravel::abort(404))
}

async fn ensure_boleto_released_tx(
    tx: &mut Transaction<'_>,
    request: &ChargeRequest<'_>,
    connection: &Connection,
) -> laravel::Result<()> {
    if request.kind != "boleto" || connection.environment != "producao" {
        return Ok(());
    }
    let released = tx
        .query("SELECT boleto_liberado FROM firms WHERE id=$1")
        .bind(request.firm_id)
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    if !released {
        return validation_error(
            "kind",
            "Boleto em produção bloqueado: registre a confirmação escrita do provedor conforme a regra 15 e o ADR 0034.",
        );
    }
    Ok(())
}

/// A number that cannot be read counts as missing, as on every other page.
async fn contact_document_tx(tx: &mut Transaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<String> {
    let document = tx
        .query("SELECT document_encrypted FROM finance_contact_documents WHERE firm_id=$1 AND contact_id=$2")
        .bind(firm_id)
        .bind(contact_id)
        .scalar::<String>()
        .await?;
    let Some(document) = document.as_deref().and_then(readable) else {
        return validation_error(
            "document",
            "Complete o CPF ou CNPJ do contato antes de gerar a cobrança.",
        );
    };
    Ok(document)
}

async fn remaining_cents_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    title_id: i64,
    title_cents: i64,
) -> laravel::Result<i64> {
    let paid = tx.query("SELECT COALESCE(sum(principal_cents),0)::bigint FROM finance_title_settlements WHERE firm_id=$1 AND title_id=$2 AND reversed_by_entry_id IS NULL")
        .bind(firm_id).bind(title_id).scalar::<i64>().await?.unwrap_or(0);
    title_cents
        .checked_sub(paid)
        .filter(|value| *value > 0)
        .ok_or_else(|| laravel::abort(422))
}

async fn title_charge_terms_tx(tx: &mut Transaction<'_>, firm_id: i64, title_id: i64) -> laravel::Result<ChargeTerms> {
    let terms = tx.query("SELECT multa_bps,encargos_mode,contratual_monthly_bps FROM finance_title_charges WHERE firm_id=$1 AND title_id=$2")
        .bind(firm_id).bind(title_id).select_one_as::<(i32,String,Option<i32>)>().await?;
    let (multa_bps, encargos_mode, monthly_bps) = terms.unwrap_or((0, "legal".to_owned(), None));
    let interest_monthly_bps = if encargos_mode == "contratual" {
        monthly_bps.unwrap_or(0)
    } else {
        0
    };
    Ok(ChargeTerms {
        multa_bps,
        encargos_mode,
        interest_monthly_bps,
    })
}

async fn stored_charge_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    connection_id: i64,
    title_id: i64,
) -> laravel::Result<Option<StoredCharge>> {
    let row = tx.query("SELECT id,external_reference,provider_charge_id,status,kind,amount_cents,due_on::text,payer_name_encrypted,payer_document_encrypted,multa_bps_snapshot,encargos_mode_snapshot,interest_monthly_bps_snapshot,cancellation_error_code FROM finance_charges WHERE firm_id=$1 AND connection_id=$2 AND title_id=$3 AND status IN ('criando','aguardando_dados','pendente','confirmado','cancelamento_pendente','requer_conciliacao','erro') ORDER BY id DESC LIMIT 1 FOR UPDATE")
        .bind(firm_id).bind(connection_id).bind(title_id)
        .select_one_as::<(i64,Option<String>,Option<String>,String,String,i64,String,LenientEncrypted<String>,LenientEncrypted<String>,i32,String,i32,Option<String>)>().await?;
    Ok(row.map(|row| StoredCharge {
        id: row.0,
        external_reference: row.1,
        provider_charge_id: row.2,
        status: row.3,
        kind: row.4,
        amount_cents: row.5,
        due_on: row.6,
        payer_name: row.7,
        payer_document: row.8,
        multa_bps: row.9,
        interest_monthly_bps: row.11,
        cancellation_error: row.12,
    }))
}

impl Draft<'_> {
    /// A retry must repeat the stored attempt exactly; its snapshots and payer win over fresh values.
    fn reuse(&self, stored: StoredCharge) -> laravel::Result<ChargeState> {
        if stored.status == "erro" && stored.provider_charge_id.is_some() {
            return validation_error(
                "title_id",
                "Esta cobrança exige revisão administrativa antes de uma nova tentativa.",
            );
        }
        let same = stored.kind == self.request.kind
            && stored.amount_cents == self.amount_cents
            && stored.due_on == self.request.due_on;
        if !same {
            return validation_error(
                "title_id",
                "Já existe uma tentativa de cobrança com outros dados para este título.",
            );
        }
        let id = stored.id;
        let (Ok(name), Ok(document)) = (
            stored.payer_name.read("finance_charges", id),
            stored.payer_document.read("finance_charges", id),
        ) else {
            return validation_error("title_id", UNREADABLE_PAYER);
        };
        let payer = Payer {
            name: name.unwrap_or(&self.title.contact_name).clone(),
            document: document.unwrap_or(&self.document).clone(),
        };
        Ok(ChargeState {
            id,
            provider_charge_id: stored.provider_charge_id,
            external_reference: stored
                .external_reference
                .unwrap_or_else(|| format!("actaz-finance-charge-{id}")),
            status: stored.status,
            cancellation_error: stored.cancellation_error,
            payer,
            multa_bps: stored.multa_bps,
            interest_monthly_bps: stored.interest_monthly_bps,
        })
    }
}

/// Inserts a new `criando` charge with its encrypted payer snapshot and audit entry.
async fn insert_charge_tx(
    tx: &mut Transaction<'_>,
    draft: &Draft<'_>,
    connection: &Connection,
) -> laravel::Result<ChargeState> {
    let request = draft.request;
    let (firm_id, kind) = (request.firm_id, request.kind);
    let charge_id = insert_charge_row_tx(tx, draft, connection).await?;
    let external_reference = format!("actaz-finance-charge-{charge_id}");
    tx.query("UPDATE finance_charges SET external_reference=$1 WHERE firm_id=$2 AND id=$3")
        .bind(external_reference.as_str())
        .bind(firm_id)
        .bind(charge_id)
        .update()
        .await?;
    let user_id = request.audit_user_id;
    audit(
        tx,
        firm_id,
        user_id,
        "finance.charge.created",
        "FinanceCharge",
        charge_id,
        json!({"kind": kind}),
    )
    .await?;
    Ok(ChargeState {
        id: charge_id,
        provider_charge_id: None,
        external_reference,
        status: "criando".to_owned(),
        cancellation_error: None,
        payer: Payer {
            name: draft.title.contact_name.clone(),
            document: draft.document.as_str().to_owned(),
        },
        multa_bps: draft.terms.multa_bps,
        interest_monthly_bps: draft.terms.interest_monthly_bps,
    })
}

async fn insert_charge_row_tx(
    tx: &mut Transaction<'_>,
    draft: &Draft<'_>,
    connection: &Connection,
) -> laravel::Result<i64> {
    let request = draft.request;
    let name_encrypted = crypt::encrypt_string(&draft.title.contact_name)?;
    let document_encrypted = crypt::encrypt_string(draft.document.as_str())?;
    tx.query("INSERT INTO finance_charges(firm_id,connection_id,title_id,provider,kind,amount_cents,due_on,status,payment_payload_encrypted,generic_description,contact_id,payer_name_encrypted,payer_document_encrypted,multa_bps_snapshot,encargos_mode_snapshot,interest_monthly_bps_snapshot,credential_version_snapshot) VALUES($1,$2,$3,$4,$5,$6,$7::date,'criando',NULL,$8,$9,$10,$11,$12,$13,$14,$15) RETURNING id")
        .bind(request.firm_id).bind(connection.id).bind(request.title_id).bind(connection.provider.as_str()).bind(request.kind).bind(draft.amount_cents).bind(request.due_on).bind(draft.description.as_str()).bind(draft.title.contact_id).bind(name_encrypted.as_str()).bind(document_encrypted.as_str()).bind(draft.terms.multa_bps).bind(draft.terms.encargos_mode.as_str()).bind(draft.terms.interest_monthly_bps).bind(connection.credential_version)
        .insert_returning_id().await?.ok_or_else(|| laravel::abort(500))
}

async fn save_payer_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
    state: &ChargeState,
) -> laravel::Result<()> {
    let saved_name = crypt::encrypt_string(&state.payer.name)?;
    let saved_document = crypt::encrypt_string(&state.payer.document)?;
    tx.query("UPDATE finance_charges SET external_reference=COALESCE(external_reference,$1),contact_id=$2,payer_name_encrypted=COALESCE(payer_name_encrypted,$3),payer_document_encrypted=COALESCE(payer_document_encrypted,$4) WHERE firm_id=$5 AND id=$6")
        .bind(state.external_reference.as_str()).bind(contact_id).bind(saved_name.as_str()).bind(saved_document.as_str()).bind(firm_id).bind(state.id).update().await?;
    Ok(())
}
