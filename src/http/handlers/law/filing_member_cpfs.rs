//! The administrator records whose certificate each member may store (#457, ADR 0079).

use laravel::auth::Authenticated;
use laravel::prelude::*;
use serde::Serialize;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FilingMemberCpf, Firm, FirmUser, User};
use crate::services::court_filing::credentials;
use crate::support::br_documents::mask_cpf;

#[laravel::input]
#[validate(authenticated)]
pub struct MemberCpfInput {
    #[validate(required.message("Selecione o membro da equipe."))]
    pub user_id: i64,
    #[validate(required.message("Informe o CPF."), max_length(20).message("CPF inválido."))]
    pub cpf: String,
}

#[derive(Serialize)]
pub(super) struct MemberCpfView {
    user_id: i64,
    name: String,
    cpf_masked: Option<String>,
    /// Recorded, and no key opens it: it must be recorded again (#519).
    cpf_unreadable: bool,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<MemberCpfInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    credentials::record_member_cpf(&ctx.firm, &user, input.user_id, &input.cpf).await?;
    Ok(Redirect::to("/erp/juridico/certificados").with("status", "CPF do titular registrado."))
}

/// Every active member with the CPF on file, for the administrator. Everybody else gets an empty list.
pub(super) async fn member_cpf_views(firm: &Firm, is_admin: bool) -> laravel::Result<Vec<MemberCpfView>> {
    if !is_admin {
        return Ok(Vec::new());
    }
    let member_ids: Vec<i64> = FirmUser::query()
        .filter(FirmUser::firm_id.eq(firm.id) & FirmUser::active.eq(true) & FirmUser::removed_at.is_null())
        .get()
        .await?
        .into_iter()
        .map(|m| m.user_id)
        .collect();
    let recorded = FilingMemberCpf::query()
        .filter(FilingMemberCpf::firm_id.eq(firm.id))
        .get()
        .await?;
    let mut views: Vec<MemberCpfView> = User::query()
        .filter(User::id.is_in(member_ids))
        .get()
        .await?
        .into_iter()
        .map(|u| MemberCpfView {
            user_id: u.id,
            name: u.name,
            cpf_masked: recorded
                .iter()
                .find(|r| r.user_id == u.id)
                .map(|r| mask_cpf(&r.cpf_hint)),
            cpf_unreadable: recorded
                .iter()
                .any(|r| r.user_id == u.id && r.cpf.read("filing_member_cpfs", r.id).is_err()),
        })
        .collect();
    views.sort_by_cached_key(|v| (v.name.to_lowercase(), v.user_id));
    Ok(views)
}
