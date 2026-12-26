//! Staff release a document of a case to its client, and take it back (#519, ADR 0058).
use laravel::auth::Authenticated;
use laravel::prelude::*;
use serde::Serialize;

use crate::http::links::firm_address;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{
    Firm, LEVEL_NORMAL, LegalCase, LegalCasePolicy, PortalAccessPolicy, User, VaultDocument, VaultDocumentPolicy,
};
use crate::services::portal::{self, CaseRelease, NewDocumentRelease, RequestNotice};
use crate::services::vault;
use crate::support::lenient_encrypted::NotThePlaceholder;

const MAX_OPTIONS: u64 = 200;

#[laravel::input]
#[validate(authenticated)]
pub struct DocumentReleaseInput {
    #[validate(required.message("Escolha o documento."))]
    pub vault_document_id: i64,
    /// The version the page showed.
    #[validate(required.message("Escolha o documento de novo."))]
    pub version_number: i32,
    #[validate(required.message("Escreva o nome que o cliente vai ler."), max_length(200).message("Use até :max caracteres."), NotThePlaceholder)]
    pub name: String,
}

pub fn routes(route: &mut Router) {
    route.post("/erp/juridico/cases/{case_id}/portal/documentos", release);
    route.delete("/erp/juridico/cases/{case_id}/portal/documentos/{id}", withdraw);
}

/// A document of the case that may still go to the client.
#[derive(Serialize)]
pub struct ReleasableDocument {
    id: i64,
    title: String,
    /// The page then leaves the name for the client empty.
    title_unreadable: bool,
    version_number: i32,
}

/// What the portal panel of a case shows about documents.
#[derive(Serialize)]
pub struct CaseReleases {
    released: Vec<CaseRelease>,
    /// Without this right there are no `options`, whatever the case has.
    can_see_vault: bool,
    options: Vec<ReleasableDocument>,
}

/// `None` for a person who does not manage the portal of this case, and for a case in secrecy.
pub(in crate::http::handlers) async fn case_releases(
    user: &User,
    legal_case: &LegalCase,
) -> laravel::Result<Option<CaseReleases>> {
    if !legal_case.can_be_released_to_client() || !PortalAccessPolicy::manage(user, legal_case.firm_id).await {
        return Ok(None);
    }
    let released = portal::releases_of_case(legal_case.firm_id, legal_case.id).await?;
    let can_see_vault = VaultDocumentPolicy::view(user, &legal_case.firm_id).await;
    let options = match can_see_vault {
        true => releasable_documents(user, legal_case, &released).await?,
        false => Vec::new(),
    };
    Ok(Some(CaseReleases {
        released,
        can_see_vault,
        options,
    }))
}

async fn releasable_documents(
    user: &User,
    legal_case: &LegalCase,
    released: &[CaseRelease],
) -> laravel::Result<Vec<ReleasableDocument>> {
    let released: Vec<i64> = released.iter().map(|release| release.vault_document_id).collect();
    let documents = VaultDocument::query()
        .filter(
            VaultDocument::firm_id.eq(legal_case.firm_id)
                & VaultDocument::legal_case_id.eq(Some(legal_case.id))
                & VaultDocument::id.is_not_in(released)
                & VaultDocument::confidentiality_level.eq(LEVEL_NORMAL)
                & VaultDocument::portal_requirement_id.is_null()
                & VaultDocument::deleted_at.is_null()
                & VaultDocument::erased_at.is_null(),
        )
        .order_by(VaultDocument::id.desc())
        .limit(MAX_OPTIONS)
        .get()
        .await?;
    let mut options = Vec::new();
    for document in documents {
        if document.is_visible_to(user).await? {
            options.push(ReleasableDocument {
                id: document.id,
                title: vault::shown_title(&document),
                title_unreadable: vault::title(&document).is_err(),
                version_number: document.current_version_number,
            });
        }
    }
    Ok(options)
}

/// The case, for a person who may manage its portal.
async fn managed_case(user: &User, firm_id: i64, case_id: i64) -> laravel::Result<LegalCase> {
    user.authorize(PortalAccessPolicy::manage, firm_id).await?;
    let legal_case = LegalCase::find_visible(user.id, firm_id, case_id).await?;
    user.authorize(LegalCasePolicy::update, &legal_case).await?;
    Ok(legal_case)
}

/// A document this person may read, of this case; otherwise `404`.
async fn ensure_readable(user: &User, legal_case: &LegalCase, document_id: i64) -> laravel::Result<()> {
    user.authorize(VaultDocumentPolicy::view, &legal_case.firm_id).await?;
    let document = VaultDocument::query()
        .filter(
            VaultDocument::firm_id.eq(legal_case.firm_id)
                & VaultDocument::id.eq(document_id)
                & VaultDocument::legal_case_id.eq(Some(legal_case.id)),
        )
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    match document.is_visible_to(user).await? {
        true => Ok(()),
        false => Err(laravel::abort(404)),
    }
}

async fn release(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let origin = firm_address(&request, &ctx.firm);
    let legal_case = managed_case(&user, ctx.firm.id, case_id).await?;
    let input = request.validate::<DocumentReleaseInput>().await?;
    ensure_readable(&user, &legal_case, input.vault_document_id).await?;
    let contact_id = portal::release_document(NewDocumentRelease {
        firm_id: ctx.firm.id,
        legal_case_id: legal_case.id,
        vault_document_id: input.vault_document_id,
        version_number: input.version_number,
        name: input.name.trim(),
        actor_user_id: user.id,
    })
    .await?;
    let notice = tell_client(&ctx.firm, contact_id, &origin).await;
    let status = release_status("Documento liberado", legal_case.portal_enabled, notice);
    Ok(Redirect::to(format!("/erp/juridico/cases/{}", legal_case.id)).with("status", status))
}

/// Queues the e-mail about what is released by now. An error here does not undo the release, so it is only reported: the
/// next release or invitation tells the client.
pub(super) async fn tell_client(firm: &Firm, contact_id: i64, origin: &str) -> RequestNotice {
    let notice = portal::notify_news(firm, contact_id, origin).await;
    notice.unwrap_or_else(|error| {
        laravel::report(error);
        RequestNotice::None
    })
}

/// What staff read after a release: whether the client sees it now, and whether an e-mail tells them.
pub(super) fn release_status(what: &str, is_shown: bool, notice: RequestNotice) -> String {
    let told = match (is_shown, notice) {
        (false, _) => "O cliente só o verá quando o portal deste processo for ligado.",
        (true, RequestNotice::Queued) => "O aviso vai por e-mail para o cliente.",
        (true, RequestNotice::QueuedForLater) => {
            "O cliente recebeu um aviso há pouco; o próximo vai por e-mail em até 10 minutos."
        }
        (true, RequestNotice::None) => {
            "O cliente ainda não foi avisado: ele precisa de um e-mail cadastrado e de acesso ao portal, e o envio de \
             e-mails precisa estar configurado neste sistema."
        }
    };
    format!("{what}. {told}")
}

/// The e-mails that follow a change of the portal of a case.
pub(super) struct CaseNotices {
    pub(super) releases: RequestNotice,
    pub(super) requests: RequestNotice,
}

impl CaseNotices {
    pub(super) const NONE: Self = Self {
        releases: RequestNotice::None,
        requests: RequestNotice::None,
    };

    pub(super) fn status(&self) -> String {
        let saved = "Configurações do Portal do Cliente atualizadas.";
        let about = match (
            self.requests != RequestNotice::None,
            self.releases != RequestNotice::None,
        ) {
            (false, false) => return saved.to_owned(),
            (true, false) => "dos documentos pedidos",
            (false, true) => "do que foi liberado",
            (true, true) => "dos documentos pedidos e do que foi liberado",
        };
        if [self.requests, self.releases].contains(&RequestNotice::QueuedForLater) {
            return format!(
                "{saved} O cliente recebeu um aviso há pouco; o aviso {about} vai por e-mail em até 10 minutos."
            );
        }
        format!("{saved} O aviso {about} vai por e-mail para o cliente.")
    }
}

async fn withdraw(
    Authenticated(user): Authenticated<User>,
    Params((case_id, id)): Params<(i64, i64)>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let legal_case = managed_case(&user, ctx.firm.id, case_id).await?;
    portal::withdraw_document(ctx.firm.id, legal_case.id, id, user.id).await?;
    Ok(Redirect::to(format!("/erp/juridico/cases/{}", legal_case.id))
        .with("status", "O cliente não vê mais este documento."))
}
