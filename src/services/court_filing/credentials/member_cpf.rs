//! Whose certificate may be stored: the CPF of a member, recorded by an administrator of the firm (#457).
//!
//! The holder of a certificate never types this CPF, so nobody can store the certificate of another person by
//! declaring that person's CPF as their own. A CPF never goes to a log, an error or an activity.

use laravel::crypt::{self, Encrypted};
use laravel::db::{self, FromRow, Transaction};
use serde_json::json;

use crate::models::deadline_workflow::invalid;
use crate::models::filing_credential::{KIND_A1_PFX, STATUS_ACTIVE};
use crate::models::{
    DomicilioRepresentative, FilingCredential, FilingCredentialPolicy, FilingMemberCpf, Firm, FirmUser, User,
};
use crate::services::court_filing::credentials::a1_inspect::holder_cpf_of_stored;
use crate::support::br_documents::parse_cpf;

const CPF_NOT_RECORDED: &str = "Seu CPF ainda não está cadastrado neste escritório. Peça a um administrador que o registre em \
     Certificados digitais > CPF dos titulares e tente novamente. Nada foi armazenado.";
const CPF_MISMATCH: &str = "O CPF do certificado não corresponde ao CPF cadastrado para o seu perfil neste escritório.";

/// Records or corrects the CPF of an active member of the firm.
pub async fn record_member_cpf(firm: &Firm, actor: &User, member_id: i64, raw_cpf: &str) -> laravel::Result<()> {
    if !FilingCredentialPolicy::manage_a1_opt_in(actor, firm).await {
        return Err(laravel::abort_with(
            403,
            "Somente administradores do escritório podem registrar o CPF de um membro.",
        ));
    }
    if FirmUser::active_in_firm(member_id, firm.id).await?.is_none() {
        return Err(invalid("user_id", "Selecione um membro ativo do escritório."));
    }
    let Some(cpf) = parse_cpf(raw_cpf) else {
        return Err(invalid("cpf", "CPF inválido: confira os dígitos verificadores."));
    };
    let firm_id = firm.id;
    let actor_id = actor.id;
    if FilingMemberCpf::for_member(firm_id, member_id).await?.is_none() {
        refuse_certificate_of_another(firm_id, member_id, &cpf).await?;
    }
    db::transaction(async move |tx| save_tx(tx, firm_id, actor_id, member_id, &cpf).await).await?;
    crate::models::record_activity(
        Some(firm_id),
        Some(actor_id),
        "court_filing.member_cpf_recorded",
        Some("user"),
        Some(member_id),
        json!({ "user_id": member_id }),
    )
    .await?;
    Ok(())
}

/// A certificate stored before the first CPF was recorded was never compared with one. Without a recorded CPF nobody can
/// store another, so this is asked before the transaction: opening the file takes a turn in the certificate reader.
async fn refuse_certificate_of_another(firm_id: i64, member_id: i64, cpf: &str) -> laravel::Result<()> {
    let active = FilingCredential::query()
        .filter(
            FilingCredential::firm_id.eq(firm_id)
                & FilingCredential::user_id.eq(member_id)
                & FilingCredential::kind.eq(KIND_A1_PFX)
                & FilingCredential::status.eq(STATUS_ACTIVE),
        )
        .get()
        .await?;
    for credential in &active {
        if holder_cpf_of_stored(credential).await?.as_deref() != Some(cpf) {
            return Err(invalid(
                "cpf",
                "Este membro tem um certificado A1 ativo que não corresponde a este CPF, está vencido ou não pôde ser lido. Revogue o certificado antes de registrar o CPF.",
            ));
        }
    }
    Ok(())
}

async fn save_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    actor_id: i64,
    member_id: i64,
    cpf: &str,
) -> laravel::Result<()> {
    let before = recorded_cpf_tx(tx, firm_id, member_id, true).await?;
    let changed = before.is_some_and(|b| b.as_str() != cpf);
    if changed && has_active_a1_tx(tx, firm_id, member_id).await? {
        return Err(invalid(
            "cpf",
            "Este membro tem um certificado A1 ativo com o CPF atual. Revogue o certificado antes de alterar o CPF.",
        ));
    }
    tx.query(
        "INSERT INTO filing_member_cpfs (firm_id, user_id, cpf, cpf_hint, recorded_by_user_id)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (firm_id, user_id) DO UPDATE
         SET cpf = EXCLUDED.cpf, cpf_hint = EXCLUDED.cpf_hint,
             recorded_by_user_id = EXCLUDED.recorded_by_user_id, updated_at = NOW()",
    )
    .bind(firm_id)
    .bind(member_id)
    .bind(crypt::encrypt_string(cpf)?)
    .bind(&cpf[cpf.len() - 2..])
    .bind(actor_id)
    .insert()
    .await?;
    Ok(())
}

async fn has_active_a1_tx(tx: &mut Transaction<'_>, firm_id: i64, user_id: i64) -> laravel::Result<bool> {
    Ok(tx
        .query(
            "SELECT EXISTS (SELECT 1 FROM filing_credentials
             WHERE firm_id = $1 AND user_id = $2 AND kind = $3 AND status = $4)",
        )
        .bind(firm_id)
        .bind(user_id)
        .bind(KIND_A1_PFX)
        .bind(STATUS_ACTIVE)
        .scalar::<bool>()
        .await?
        .unwrap_or(false))
}

#[derive(FromRow)]
struct RecordedCpf {
    cpf: Encrypted<String>,
}

/// Locks the row: a certificate is stored and a CPF is corrected one after the other, never at the same time.
async fn recorded_cpf_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    user_id: i64,
    to_write: bool,
) -> laravel::Result<Option<Encrypted<String>>> {
    let sql = if to_write {
        "SELECT cpf FROM filing_member_cpfs WHERE firm_id = $1 AND user_id = $2 FOR UPDATE"
    } else {
        "SELECT cpf FROM filing_member_cpfs WHERE firm_id = $1 AND user_id = $2 FOR SHARE"
    };
    let rows = tx
        .query(sql)
        .bind(firm_id)
        .bind(user_id)
        .select_as::<RecordedCpf>()
        .await?;
    Ok(rows.into_iter().next().map(|row| row.cpf))
}

/// Every CPF on file for the member in this firm. Refuses when no administrator recorded one: a CPF that is only
/// in the Domicílio list may have been typed by the member, so it can contradict a certificate but not prove it.
pub(super) async fn require_recorded_cpfs(firm_id: i64, user_id: i64) -> laravel::Result<MemberCpfs> {
    let Some(recorded) = FilingMemberCpf::for_member(firm_id, user_id).await? else {
        return Err(invalid("pfx", CPF_NOT_RECORDED));
    };
    let representatives = DomicilioRepresentative::query()
        .filter(DomicilioRepresentative::firm_id.eq(firm_id) & DomicilioRepresentative::user_id.eq(user_id))
        .get()
        .await?;
    let mut all = vec![recorded.cpf];
    all.extend(representatives.into_iter().map(|r| r.cpf));
    Ok(MemberCpfs(all))
}

pub(super) struct MemberCpfs(Vec<Encrypted<String>>);

impl MemberCpfs {
    pub(super) fn require_match(&self, certificate_cpf: &str) -> laravel::Result<()> {
        if self.0.iter().any(|cpf| digits(cpf) != certificate_cpf) {
            return Err(invalid("pfx", CPF_MISMATCH));
        }
        Ok(())
    }
}

/// Asked again in the transaction that stores the certificate.
pub(super) async fn require_recorded_cpf_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    user_id: i64,
    certificate_cpf: &str,
) -> laravel::Result<()> {
    match recorded_cpf_tx(tx, firm_id, user_id, false).await? {
        None => Err(invalid("pfx", CPF_NOT_RECORDED)),
        Some(cpf) if digits(&cpf) != certificate_cpf => Err(invalid("pfx", CPF_MISMATCH)),
        Some(_) => Ok(()),
    }
}

fn digits(cpf: &Encrypted<String>) -> String {
    cpf.as_str().chars().filter(char::is_ascii_digit).collect()
}
