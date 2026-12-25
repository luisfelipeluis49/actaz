//! The rules that run again under the locks, before a number is claimed (#439, #459, ADR 0086).

use crate::models::deadline_workflow::invalid;

use super::contract::EmissionCheck;
use super::issuance::{PreviewConfirmation, current_sao_paulo_iso};
use super::issuance_store::ClaimInput;
use super::note_answers::{NoteAnswers, NoteQuestions};
use super::preview::{emission_check, resolved_service_description};
use super::tax_checks::{collect_competence_issues, collect_tax_consistency_issues};

/// The invoice with everything the person answered for this note.
pub(super) fn claim_check<'a>(req: &'a ClaimInput<'_>, description: &'a str, now_iso: &'a str) -> EmissionCheck<'a> {
    let dates = (now_iso, req.start);
    EmissionCheck {
        purchase: req.confirm.purchase.as_ref(),
        ..emission_check(req.inv, req.settings, req.taker.as_ref(), description, dates)
            .with_answers(&req.confirm.answers)
    }
}

pub(super) fn check_tax_rules_before_claim(req: &ClaimInput<'_>, resends_stored: bool) -> laravel::Result<()> {
    let mut issues = Vec::new();
    let (description, now) = (resolved_service_description(req.inv), current_sao_paulo_iso());
    let check = EmissionCheck {
        resends_stored_request: resends_stored,
        ..claim_check(req, &description, &now)
    };
    collect_tax_consistency_issues(req.inv, &check, &mut issues);
    collect_competence_issues(req.inv, &mut issues);
    issues.extend(req.provider.emission_issues(&check));
    if let Some(first) = issues.first() {
        return Err(invalid("nfse", first));
    }
    if resends_stored {
        return ensure_answers_match(&NoteQuestions::default(), req.confirm);
    }
    if req.provider.client_questions(&check).purchase && check.purchase.is_none() {
        return Err(invalid(
            "purchase_kind",
            "O cliente é um órgão público. Informe como o pagamento e o serviço se relacionam.",
        ));
    }
    ensure_answers_match(&req.provider.note_questions(&check), req.confirm)
}

/// An answer to a question that is not asked would be ignored in silence, and a late note needs a person who read what
/// it can cost.
fn ensure_answers_match(questions: &NoteQuestions, confirm: &PreviewConfirmation) -> laravel::Result<()> {
    let NoteAnswers {
        service_date,
        fixed_iss_form,
    } = &confirm.answers;
    let unasked = (service_date.is_some() && questions.service_date.is_none())
        || (fixed_iss_form.is_some() && questions.fixed_iss.is_none());
    if unasked {
        return Err(invalid(
            "preview",
            "A nota não precisa mais de uma das respostas da prévia. Revise a nova prévia antes de confirmar.",
        ));
    }
    if questions.late_notice.is_some() && !confirm.late_notice_seen {
        return Err(invalid(
            "preview",
            "A nota sai depois do prazo legal. Revise na nova prévia o prazo e a multa antes de confirmar.",
        ));
    }
    Ok(())
}
