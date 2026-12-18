use laravel::auth::Authenticated;
use laravel::db;
use laravel::prelude::*;
use laravel::time::civil;

use super::{PATH, optional_id, required_field};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::sealed_case_view::SURFACE_VAULT;
use crate::models::{
    Contact, ContactPolicy, FirmSecurityPolicy, LegalCase, LegalCasePolicy, ORIGIN_DIGITALIZADO, ORIGIN_NATO_DIGITAL,
    STATE_ARQUIVADO, STATE_RASCUNHO, STATE_SOLICITADO, SealedCaseView, User, VaultDocumentPolicy,
};
use crate::services::crm_funnel::field_error;
use crate::services::ged::{self, DigitizationInput};
use crate::services::vault::{self, DOCUMENT_KINDS, MAX_DOCUMENT_BYTES, NewDocument};

pub(super) async fn store(
    Authenticated(user): Authenticated<User>,
    request: super::super::secure_upload::SecureMultipartRequest,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(VaultDocumentPolicy::upload, &ctx.firm.id).await?;
    let input = super::super::secure_upload::parse(request, "file", MAX_DOCUMENT_BYTES).await?;
    let title = required_field(&input.fields, "title", "Informe um título para o documento.")?;
    if title.chars().count() > 255 {
        return Err(field_error("title", "Use até 255 caracteres."));
    }
    let kind = required_field(&input.fields, "kind", "Selecione um tipo de documento.")?;
    if !DOCUMENT_KINDS.contains(&kind.as_str()) {
        return Err(field_error("kind", "Selecione um tipo de documento válido."));
    }
    let legal_case_id = optional_id(&input.fields, "legal_case_id")?;
    let contact_id = optional_id(&input.fields, "contact_id")?;

    let legal_case = match legal_case_id {
        Some(id) => {
            let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, id).await?;
            if !LegalCasePolicy::view(&user, &legal_case).await {
                return Err(laravel::abort(404));
            }
            Some(legal_case)
        }
        None => None,
    };
    if let Some(contact_id) = contact_id {
        let contact = Contact::query()
            .filter(Contact::firm_id.eq(ctx.firm.id) & Contact::id.eq(contact_id))
            .first()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        user.authorize(ContactPolicy::view, &contact).await?;
        if legal_case
            .as_ref()
            .is_some_and(|case| case.contact_id.is_some_and(|id| id != contact_id))
        {
            return Err(field_error(
                "contact_id",
                "O contato selecionado não pertence ao processo.",
            ));
        }
    }

    let default_level = FirmSecurityPolicy::default_vault_level(ctx.firm.id).await?;
    let initial_state = input
        .fields
        .get("lifecycle_state")
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(STATE_ARQUIVADO);
    if !matches!(initial_state, STATE_SOLICITADO | STATE_RASCUNHO | STATE_ARQUIVADO) {
        return Err(field_error("lifecycle_state", "Estado inicial inválido."));
    }
    let requires_review = input
        .fields
        .get("requires_review")
        .is_some_and(|v| v == "true" || v == "1" || v == "on");
    if requires_review && initial_state == STATE_ARQUIVADO {
        return Err(field_error(
            "lifecycle_state",
            "Documentos que exigem revisão devem iniciar em 'solicitado' ou 'rascunho'.",
        ));
    }
    let origin = input
        .fields
        .get("document_origin")
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(ORIGIN_NATO_DIGITAL);
    if origin != ORIGIN_NATO_DIGITAL && origin != ORIGIN_DIGITALIZADO {
        return Err(field_error("document_origin", "Origem do documento inválida."));
    }
    let digitized_at = if origin == ORIGIN_DIGITALIZADO {
        let raw = required_field(
            &input.fields,
            "digitized_at",
            "Informe a data da digitalização (Decreto 10.278/2020).",
        )?;
        Some(
            raw.parse::<civil::Date>()
                .map_err(|_| field_error("digitized_at", "Informe uma data válida (AAAA-MM-DD)."))?,
        )
    } else {
        None
    };
    let digitized_by_name = if origin == ORIGIN_DIGITALIZADO {
        Some(required_field(
            &input.fields,
            "digitized_by_name",
            "Informe o responsável pela digitalização (Decreto 10.278/2020).",
        )?)
    } else {
        None
    };
    let digitization_document_type = if origin == ORIGIN_DIGITALIZADO {
        Some(required_field(
            &input.fields,
            "digitization_document_type",
            "Informe o tipo documental (Decreto 10.278/2020).",
        )?)
    } else {
        None
    };
    let digitization_process = if origin == ORIGIN_DIGITALIZADO {
        Some(required_field(
            &input.fields,
            "digitization_process",
            "Informe a descrição do processo de digitalização (Decreto 10.278/2020).",
        )?)
    } else {
        None
    };

    let mut stored_doc = vault::store_bytes(
        ctx.firm.id,
        NewDocument {
            title: &title,
            kind: &kind,
            legal_case_id: legal_case.as_ref().map(|case| case.id),
            contact_id,
            uploaded_by_id: Some(user.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        input.bytes,
    )
    .await?;
    if default_level != crate::models::LEVEL_NORMAL {
        let doc_id = stored_doc.id;
        db::query!(
            "UPDATE vault_documents SET confidentiality_level = {default_level}
             WHERE firm_id = {ctx.firm.id} AND id = {doc_id}"
        )
        .update()
        .await?;
        stored_doc.confidentiality_level = default_level;
    }
    if initial_state != STATE_ARQUIVADO || requires_review {
        let draft_author = if initial_state == STATE_RASCUNHO {
            Some(user.id)
        } else {
            None
        };
        db::query!(
            "UPDATE vault_documents
             SET lifecycle_state = {initial_state},
                 requires_review = {requires_review},
                 draft_author_id = {draft_author}
             WHERE firm_id = {ctx.firm.id} AND id = {stored_doc.id}"
        )
        .update()
        .await?;
    }
    if origin == ORIGIN_DIGITALIZADO {
        ged::save_digitization_metadata(
            ctx.firm.id,
            stored_doc.id,
            DigitizationInput {
                document_origin: origin,
                digitized_at,
                digitized_by_name: digitized_by_name.as_deref(),
                digitization_document_type: digitization_document_type.as_deref(),
                digitization_process: digitization_process.as_deref(),
            },
        )
        .await?;
    }
    if initial_state == STATE_ARQUIVADO
        && let Some(case) = &legal_case
        && matches!(case.status.as_str(), "closed" | "archived")
        && let Some(closed_on) = case.closed_on
    {
        db::transaction(async |tx| {
            ged::recompute_case_documents_retention_in(tx, ctx.firm.id, case.id, &case.status, Some(closed_on)).await
        })
        .await?;
    }
    if let Some(legal_case) = legal_case {
        SealedCaseView::record(user.id, &legal_case, SURFACE_VAULT).await?;
    }
    Ok(Redirect::to(PATH).with("status", "Documento salvo no Cofre."))
}
