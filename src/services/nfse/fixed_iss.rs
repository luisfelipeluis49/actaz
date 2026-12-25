//! How the ISS rate is written for a firm that pays a fixed ISS, where the city's documents do not say it (#459,
//! ADR 0086).
//!
//! The note must carry a rate although no ISS belongs to it. ActaZ asks the city in test mode, first with zero, and
//! keeps the form that a test accepted. A real note uses only that form.

use laravel::db::{self, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::contract::EmissionCheck;
use super::issuance_finalize::audit_nfse_event;
use super::provider::{EmitDpsOutcome, NfseProvider, NfseTransportError};
use super::settings::FirmNfseSettings;
use super::settings_store::lock_existing_settings_tx;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FixedIssForm {
    /// The rate goes as zero.
    Zero,
    /// The rate goes as 5%, and the authority itself sets the ISS to zero.
    Five,
}

impl FixedIssForm {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "zero" => Some(Self::Zero),
            "five" => Some(Self::Five),
            _ => None,
        }
    }

    const fn as_db(self) -> &'static str {
        match self {
            Self::Zero => "zero",
            Self::Five => "five",
        }
    }

    pub(super) const fn rate_bps(self) -> i32 {
        match self {
            Self::Zero => 0,
            Self::Five => 500,
        }
    }
}

/// What the tests of this firm have shown. Another CNPJ, municipal registration or service code clears it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixedIssRecord {
    /// The form that a successful test accepted. The days are in São Paulo time (`YYYY-MM-DD`).
    pub fixed_iss_form: Option<FixedIssForm>,
    pub fixed_iss_form_accepted_on: Option<String>,
    pub fixed_iss_zero_refused_on: Option<String>,
}

/// Asked in test mode after the authority refused zero.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FixedIssQuestion {
    pub zero_refused_on: String,
}

/// What an answer of the authority says about a form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FixedIssLesson {
    Accepted(FixedIssForm),
    Refused(FixedIssForm),
}

/// Why no form can be used for a note yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NoForm {
    /// A real note needs a form that a test accepted.
    NeedsTest,
    /// Zero was refused, and a person chooses what the next test sends.
    ChooseForm,
    /// 5% comes only after zero was refused.
    ZeroFirst,
}

/// The form this note would carry.
pub(super) fn form_to_send(check: &EmissionCheck<'_>) -> Result<FixedIssForm, NoForm> {
    let record = &check.settings.fixed_iss;
    if let Some(accepted) = record.fixed_iss_form {
        return Ok(accepted);
    }
    if !in_test_mode(check.settings) {
        return Err(NoForm::NeedsTest);
    }
    let zero_refused = record.fixed_iss_zero_refused_on.is_some();
    match check.fixed_iss_form {
        Some(FixedIssForm::Five) if !zero_refused => Err(NoForm::ZeroFirst),
        Some(form) => Ok(form),
        None if zero_refused => Err(NoForm::ChooseForm),
        None => Ok(FixedIssForm::Zero),
    }
}

pub(super) fn form_question(check: &EmissionCheck<'_>) -> Option<FixedIssQuestion> {
    let record = &check.settings.fixed_iss;
    let asks = check.fixed_iss && in_test_mode(check.settings) && record.fixed_iss_form.is_none();
    let zero_refused_on = record.fixed_iss_zero_refused_on.clone().filter(|_| asks)?;
    Some(FixedIssQuestion { zero_refused_on })
}

fn in_test_mode(settings: &FirmNfseSettings) -> bool {
    settings.environment == "homologacao"
}

/// The part of an answer that can teach something about the rate.
pub enum LotAnswer {
    /// A test found nothing wrong and created nothing.
    Validated,
    Refused(String),
}

impl LotAnswer {
    pub(super) fn read(reply: &Result<EmitDpsOutcome, NfseTransportError>) -> Option<Self> {
        match reply {
            Ok(EmitDpsOutcome::ValidatedOnly {
                names_a_note: false, ..
            }) => Some(Self::Validated),
            Ok(EmitDpsOutcome::Rejected { code, .. }) => Some(Self::Refused(code.clone())),
            _ => None,
        }
    }

    pub(super) fn lesson(&self, form: FixedIssForm, is_rate_refusal: fn(&str) -> bool) -> Option<FixedIssLesson> {
        match self {
            Self::Validated => Some(FixedIssLesson::Accepted(form)),
            Self::Refused(code) => is_rate_refusal(code).then_some(FixedIssLesson::Refused(form)),
        }
    }
}

/// The document of an emission and who sent it, for the activity log.
#[derive(Clone, Copy)]
pub(super) struct TaughtBy {
    pub firm_id: i64,
    pub actor_id: i64,
    pub document_id: i64,
}

/// Runs after the answer is stored on the document, so a failure here loses only the lesson: the next test repeats it.
pub(super) async fn learn_from_answer(
    by: TaughtBy,
    provider: &dyn NfseProvider,
    signed_request: &str,
    answer: &LotAnswer,
) {
    let learned = db::transaction(async |tx| learn_tx(tx, by.firm_id, provider, signed_request, answer).await).await;
    match learned {
        Ok(Some(lesson)) => {
            let (form, accepted) = match lesson {
                FixedIssLesson::Accepted(form) => (form, true),
                FixedIssLesson::Refused(form) => (form, false),
            };
            let meta = json!({ "nfse_document_id": by.document_id, "form": form, "accepted": accepted });
            let action = "finance.nfse.fixed_iss_form_answered";
            audit_nfse_event(by.firm_id, by.actor_id, by.document_id, action, meta).await;
        }
        Ok(None) => {}
        Err(error) => tracing::error!(
            firm_id = by.firm_id,
            document_id = by.document_id,
            "failed to keep the answer about the fixed ISS rate: {error}"
        ),
    }
}

// An open preview may show another form than the one that counts now, so its revision must stop matching.
const KEEP_ACCEPTED_SQL: &str = "UPDATE firm_nfse_settings
    SET fixed_iss_form = $1, fixed_iss_form_accepted_at = NOW(), revision = revision + 1, updated_at = NOW()
    WHERE firm_id = $2";
const KEEP_REFUSED_SQL: &str = "UPDATE firm_nfse_settings
    SET fixed_iss_zero_refused_at = CASE WHEN $1 = 'zero' THEN NOW() ELSE fixed_iss_zero_refused_at END,
        fixed_iss_form_accepted_at = CASE WHEN fixed_iss_form <> $1 THEN fixed_iss_form_accepted_at END,
        fixed_iss_form = CASE WHEN fixed_iss_form <> $1 THEN fixed_iss_form END,
        revision = revision + 1, updated_at = NOW()
    WHERE firm_id = $2";

/// The settings may have changed since the request was signed, so the provider compares the two under the lock.
async fn learn_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    provider: &dyn NfseProvider,
    signed_request: &str,
    answer: &LotAnswer,
) -> laravel::Result<Option<FixedIssLesson>> {
    let Some(settings) = lock_existing_settings_tx(tx, firm_id).await? else {
        return Ok(None);
    };
    let Some(lesson) = provider.fixed_iss_lesson(signed_request, &settings, answer) else {
        return Ok(None);
    };
    let (sql, form) = match lesson {
        FixedIssLesson::Accepted(form) if settings.fixed_iss.fixed_iss_form == Some(form) => return Ok(None),
        FixedIssLesson::Accepted(form) => (KEEP_ACCEPTED_SQL, form),
        FixedIssLesson::Refused(form) => (KEEP_REFUSED_SQL, form),
    };
    tx.query(sql).bind(form.as_db()).bind(firm_id).update().await?;
    Ok(Some(lesson))
}

/// The answers belong to one CNPJ, registration and service code.
pub(super) async fn forget_answers_tx(tx: &mut Transaction<'_>, firm_id: i64) -> laravel::Result<()> {
    tx.query(
        "UPDATE firm_nfse_settings
         SET fixed_iss_form = NULL, fixed_iss_form_accepted_at = NULL, fixed_iss_zero_refused_at = NULL
         WHERE firm_id = $1",
    )
    .bind(firm_id)
    .update()
    .await?;
    Ok(())
}
