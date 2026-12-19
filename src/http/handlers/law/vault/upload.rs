use laravel::auth::Authenticated;
use laravel::db;
use laravel::prelude::*;
use laravel::time::civil;
use std::collections::HashMap;

use super::{PATH, optional_id, required_field};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::sealed_case_view::SURFACE_VAULT;
use crate::models::{
    Contact, ContactPolicy, FirmSecurityPolicy, LegalCase, LegalCasePolicy, ORIGIN_DIGITALIZADO, ORIGIN_NATO_DIGITAL,
    STATE_ARQUIVADO, STATE_RASCUNHO, STATE_SOLICITADO, SealedCaseView, User, VaultDocument, VaultDocumentPolicy,
};
use crate::services::crm_funnel::field_error;
use crate::services::ged::{self, DigitizationInput};
use crate::services::vault::{self, DOCUMENT_KINDS, MAX_DOCUMENT_BYTES, NewDocument};

type Fields = HashMap<String, String>;

pub(super) async fn store(
    Authenticated(user): Authenticated<User>,
    request: super::super::secure_upload::SecureMultipartRequest,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(VaultDocumentPolicy::upload, &ctx.firm.id).await?;
    let input = super::super::secure_upload::parse(request, "file", MAX_DOCUMENT_BYTES).await?;
    let (title, kind) = title_and_kind(&input.fields)?;
    let (legal_case, contact_id) = authorize_links(&user, ctx.firm.id, &input.fields).await?;

    let default_level = FirmSecurityPolicy::default_vault_level(ctx.firm.id).await?;
    let (initial_state, requires_review) = initial_lifecycle(&input.fields)?;
    let digitization = Digitization::parse(&input.fields)?;

    let new_document = NewDocument {
        title: &title,
        kind: &kind,
        legal_case_id: legal_case.as_ref().map(|case| case.id),
        contact_id,
        uploaded_by_id: Some(user.id),
        retention_obligation: false,
        source_filing_proof_id: None,
        record_upload: true,
    };
    let mut stored_doc = vault::store_bytes(ctx.firm.id, new_document, input.bytes).await?;
    let settings = StorageSettings {
        default_level: &default_level,
        initial_state,
        requires_review,
    };
    apply_settings(ctx.firm.id, user.id, &mut stored_doc, &settings).await?;
    digitization.save(ctx.firm.id, stored_doc.id).await?;
    if initial_state == STATE_ARQUIVADO {
        recompute_closed_case_retention(ctx.firm.id, legal_case.as_ref()).await?;
    }
    if let Some(legal_case) = legal_case {
        SealedCaseView::record(user.id, &legal_case, SURFACE_VAULT).await?;
    }
    Ok(Redirect::to(PATH).with("status", "Documento salvo no Cofre."))
}

struct StorageSettings<'a> {
    default_level: &'a str,
    initial_state: &'a str,
    requires_review: bool,
}

/// Applies the firm's default confidentiality and the requested lifecycle state to a new document.
async fn apply_settings(
    firm_id: i64,
    user_id: i64,
    stored_doc: &mut VaultDocument,
    settings: &StorageSettings<'_>,
) -> laravel::Result<()> {
    let StorageSettings {
        default_level,
        initial_state,
        requires_review,
    } = *settings;
    if default_level != crate::models::LEVEL_NORMAL {
        let doc_id = stored_doc.id;
        db::query!(
            "UPDATE vault_documents SET confidentiality_level = {default_level}
             WHERE firm_id = {firm_id} AND id = {doc_id}"
        )
        .update()
        .await?;
        stored_doc.confidentiality_level = default_level.to_string();
    }
    if initial_state != STATE_ARQUIVADO || requires_review {
        let draft_author = (initial_state == STATE_RASCUNHO).then_some(user_id);
        db::query!(
            "UPDATE vault_documents
             SET lifecycle_state = {initial_state},
                 requires_review = {requires_review},
                 draft_author_id = {draft_author}
             WHERE firm_id = {firm_id} AND id = {stored_doc.id}"
        )
        .update()
        .await?;
    }
    Ok(())
}

fn title_and_kind(fields: &Fields) -> laravel::Result<(String, String)> {
    let title = required_field(fields, "title", "Informe um título para o documento.")?;
    if title.chars().count() > 255 {
        return Err(field_error("title", "Use até 255 caracteres."));
    }
    let kind = required_field(fields, "kind", "Selecione um tipo de documento.")?;
    if !DOCUMENT_KINDS.contains(&kind.as_str()) {
        return Err(field_error("kind", "Selecione um tipo de documento válido."));
    }
    Ok((title, kind))
}

/// Checks that the user may see the linked case and contact, and that they belong together.
async fn authorize_links(
    user: &User,
    firm_id: i64,
    fields: &Fields,
) -> laravel::Result<(Option<LegalCase>, Option<i64>)> {
    let legal_case_id = optional_id(fields, "legal_case_id")?;
    let contact_id = optional_id(fields, "contact_id")?;
    let mut legal_case = None;
    if let Some(id) = legal_case_id {
        let case = LegalCase::find_visible(user.id, firm_id, id).await?;
        if !LegalCasePolicy::view(user, &case).await {
            return Err(laravel::abort(404));
        }
        legal_case = Some(case);
    }
    let Some(contact_id) = contact_id else {
        return Ok((legal_case, None));
    };
    let contact = Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::id.eq(contact_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    user.authorize(ContactPolicy::view, &contact).await?;
    let case_contact = legal_case.as_ref().and_then(|case| case.contact_id);
    if case_contact.is_some_and(|id| id != contact_id) {
        return Err(field_error(
            "contact_id",
            "O contato selecionado não pertence ao processo.",
        ));
    }
    Ok((legal_case, Some(contact_id)))
}

fn trimmed_field<'a>(fields: &'a Fields, key: &str) -> Option<&'a str> {
    fields
        .get(key)
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// Returns the initial lifecycle state and whether the document requires review.
fn initial_lifecycle(fields: &Fields) -> laravel::Result<(&str, bool)> {
    let initial_state = trimmed_field(fields, "lifecycle_state").unwrap_or(STATE_ARQUIVADO);
    if !matches!(initial_state, STATE_SOLICITADO | STATE_RASCUNHO | STATE_ARQUIVADO) {
        return Err(field_error("lifecycle_state", "Estado inicial inválido."));
    }
    let requires_review = fields
        .get("requires_review")
        .is_some_and(|v| v == "true" || v == "1" || v == "on");
    if requires_review && initial_state == STATE_ARQUIVADO {
        return Err(field_error(
            "lifecycle_state",
            "Documentos que exigem revisão devem iniciar em 'solicitado' ou 'rascunho'.",
        ));
    }
    Ok((initial_state, requires_review))
}

/// Digitization metadata (Decreto 10.278/2020); only filled for scanned documents.
struct Digitization<'a> {
    origin: &'a str,
    at: Option<civil::Date>,
    by_name: Option<String>,
    document_type: Option<String>,
    process: Option<String>,
}

impl<'a> Digitization<'a> {
    fn parse(fields: &'a Fields) -> laravel::Result<Self> {
        let origin = trimmed_field(fields, "document_origin").unwrap_or(ORIGIN_NATO_DIGITAL);
        match origin {
            ORIGIN_NATO_DIGITAL => Ok(Self {
                origin,
                at: None,
                by_name: None,
                document_type: None,
                process: None,
            }),
            ORIGIN_DIGITALIZADO => Self::parse_scanned(fields),
            _ => Err(field_error("document_origin", "Origem do documento inválida.")),
        }
    }

    fn parse_scanned(fields: &'a Fields) -> laravel::Result<Self> {
        let raw = required_field(
            fields,
            "digitized_at",
            "Informe a data da digitalização (Decreto 10.278/2020).",
        )?;
        let at = raw
            .parse::<civil::Date>()
            .map_err(|_| field_error("digitized_at", "Informe uma data válida (AAAA-MM-DD)."))?;
        let by_name = required_field(
            fields,
            "digitized_by_name",
            "Informe o responsável pela digitalização (Decreto 10.278/2020).",
        )?;
        let document_type = required_field(
            fields,
            "digitization_document_type",
            "Informe o tipo documental (Decreto 10.278/2020).",
        )?;
        let process = required_field(
            fields,
            "digitization_process",
            "Informe a descrição do processo de digitalização (Decreto 10.278/2020).",
        )?;
        Ok(Self {
            origin: ORIGIN_DIGITALIZADO,
            at: Some(at),
            by_name: Some(by_name),
            document_type: Some(document_type),
            process: Some(process),
        })
    }

    /// Stores the metadata of a scanned document; native digital documents have none.
    async fn save(&self, firm_id: i64, document_id: i64) -> laravel::Result<()> {
        if self.origin != ORIGIN_DIGITALIZADO {
            return Ok(());
        }
        let input = DigitizationInput {
            document_origin: self.origin,
            digitized_at: self.at,
            digitized_by_name: self.by_name.as_deref(),
            digitization_document_type: self.document_type.as_deref(),
            digitization_process: self.process.as_deref(),
        };
        ged::save_digitization_metadata(firm_id, document_id, input).await
    }
}

async fn recompute_closed_case_retention(firm_id: i64, legal_case: Option<&LegalCase>) -> laravel::Result<()> {
    if let Some(case) = legal_case
        && matches!(case.status.as_str(), "closed" | "archived")
        && let Some(closed_on) = case.closed_on
    {
        db::transaction(async |tx| {
            ged::recompute_case_documents_retention_in(tx, firm_id, case.id, &case.status, Some(closed_on)).await
        })
        .await?;
    }
    Ok(())
}
