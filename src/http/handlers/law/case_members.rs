//! Who may see a restricted case: the allow-list of a sealed one (Art. 189 §1 CPC, #28, `docs/domain/sealed-cases.md`)
//! and the team of a confidential one (#519, ADR 0064).

use laravel::auth::Authenticated;
use laravel::db;
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde_json::json;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{
    CaseMember, CaseMemberPolicy, FirmUser, LEVEL_CONFIDENCIAL, LegalCase, LegalCasePolicy, User,
    VIEW_CASES_PERMISSION, record_activity,
};

/// A confidential case has at least one active person of its own. Otherwise only administrators would find it.
pub(super) const NOBODY_LEFT: &str =
    "Um processo confidencial precisa de pelo menos uma pessoa ativa que o veja: o responsável ou alguém da equipe.";

#[laravel::input]
#[validate(authenticated)]
pub struct CaseMemberInput {
    #[validate(required.message("Selecione um membro do escritório."))]
    pub user_id: i64,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    Valid(input): Valid<CaseMemberInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let legal_case = managed_case(&user, ctx.firm.id, case_id).await?;

    if FirmUser::active_in_firm(input.user_id, ctx.firm.id).await?.is_none() {
        return Err(field_error("user_id", "Selecione um membro ativo do escritório."));
    }
    if !legal_case.is_sealed
        && !FirmUser::user_has_permission(input.user_id, ctx.firm.id, VIEW_CASES_PERMISSION).await?
    {
        return Err(field_error(
            "user_id",
            "O perfil de acesso desta pessoa não permite ver processos.",
        ));
    }
    if CaseMember::add(ctx.firm.id, legal_case.id, input.user_id, Some(user.id)).await? {
        log_added(user.id, &legal_case, &[input.user_id]).await?;
    }

    let status = if legal_case.is_sealed {
        "Acesso ao processo sigiloso concedido."
    } else {
        "Pessoa adicionada à equipe do processo."
    };
    Ok(Redirect::back().with("status", status))
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params((case_id, member_user_id)): Params<(i64, i64)>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let legal_case = managed_case(&user, ctx.firm.id, case_id).await?;

    db::transaction(async |_| remove_member(&user, &legal_case, member_user_id).await).await?;

    if legal_case.is_sealed {
        return Ok(Redirect::back().with("status", "Acesso ao processo sigiloso removido."));
    }
    let status = "Pessoa removida da equipe do processo.";
    // Whoever took themselves off the team no longer has a case page to go back to.
    if !LegalCase::can_view(user.id, &legal_case).await? {
        return Ok(Redirect::to("/erp/juridico/processos").with("status", status));
    }
    Ok(Redirect::back().with("status", status))
}

/// The case stays locked, so two removals at the same time, or one and a change of the responsible lawyer, cannot leave
/// it without anybody.
async fn remove_member(user: &User, seen: &LegalCase, member_user_id: i64) -> laravel::Result<()> {
    let legal_case = LegalCase::lock(seen.firm_id, seen.id).await?;
    ensure_may_manage(user, &legal_case).await?;
    let members = CaseMember::for_case(legal_case.id).await?;
    let Some(member) = members.iter().find(|m| m.user_id == member_user_id).cloned() else {
        return Err(laravel::abort(404));
    };
    let with_access = CaseMember::with_access(&legal_case).await?;
    let somebody_stays = with_access.iter().any(|id| *id != member_user_id);
    ensure_removable(&legal_case, member_user_id, members.len(), somebody_stays)?;
    member.delete().await?;
    log_member(user.id, &legal_case, "legal_case.member_removed", member_user_id).await
}

/// Nobody's case: a sealed one keeps at least one authorized person, and the responsible lawyer of a confidential one
/// sees it in any case, so taking them off the team would only look like something.
fn ensure_removable(
    legal_case: &LegalCase,
    member_user_id: i64,
    members: usize,
    somebody_stays: bool,
) -> laravel::Result<()> {
    if legal_case.is_sealed && members <= 1 {
        return Err(field_error(
            "user_id",
            "O processo sigiloso precisa de pelo menos um membro autorizado.",
        ));
    }
    if legal_case.is_sealed {
        return Ok(());
    }
    if legal_case.responsible_user_id == Some(member_user_id) {
        return Err(field_error(
            "user_id",
            "Esta pessoa é a responsável pelo processo. Para tirar o acesso, troque o responsável em “Editar”.",
        ));
    }
    if !somebody_stays {
        return Err(field_error("user_id", NOBODY_LEFT));
    }
    Ok(())
}

/// A restricted case whose list of people the user may change. A case that the whole firm sees has no list: 404.
async fn managed_case(user: &User, firm_id: i64, case_id: i64) -> laravel::Result<LegalCase> {
    let legal_case = LegalCase::find_visible(user.id, firm_id, case_id).await?;
    ensure_may_manage(user, &legal_case).await?;
    Ok(legal_case)
}

async fn ensure_may_manage(user: &User, legal_case: &LegalCase) -> laravel::Result<()> {
    if legal_case.is_sealed {
        user.authorize(CaseMemberPolicy::manage, legal_case).await?;
    } else if legal_case.confidentiality_level == LEVEL_CONFIDENCIAL {
        user.authorize(LegalCasePolicy::manage_access, legal_case).await?;
    } else {
        return Err(laravel::abort(404));
    }
    Ok(())
}

/// One entry for each person who joined the list, with their id and no name.
pub(super) async fn log_added(actor_id: i64, legal_case: &LegalCase, people: &[i64]) -> laravel::Result<()> {
    for person in people {
        log_member(actor_id, legal_case, "legal_case.member_added", *person).await?;
    }
    Ok(())
}

async fn log_member(actor_id: i64, legal_case: &LegalCase, action: &str, member_user_id: i64) -> laravel::Result<()> {
    record_activity(
        Some(legal_case.firm_id),
        Some(actor_id),
        action,
        Some("LegalCase"),
        Some(legal_case.id),
        json!({ "user_id": member_user_id }),
    )
    .await?;
    Ok(())
}

fn field_error(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field.to_string(), message.to_string());
    errors.into()
}
