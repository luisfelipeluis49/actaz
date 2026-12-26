use super::*;

#[derive(Debug, Serialize)]
pub struct FeeAgreement {
    pub id: i64,
    pub legal_case_id: i64,
    pub client_contact_id: Option<i64>,
    pub version: i32,
    pub fee_kind: String,
    pub amount_cents: Option<String>,
    pub success_bps: Option<i32>,
    pub minimum_cents: Option<String>,
    pub contract_reference: Option<String>,
    pub contract_reference_date: Option<String>,
    pub contract_filed_on: Option<String>,
    pub has_retention_clause: bool,
    pub effective_on: String,
    pub supersedes_id: Option<i64>,
    /// On top of the fee agreed before, or in its place; `None` when it was not asked.
    pub adds_to_previous: Option<bool>,
    /// The versions whose place it takes; `None` for all of them, except success fees.
    pub replaced_versions: Option<Vec<i32>>,
}

#[derive(FromRow)]
pub(super) struct StoredAgreement {
    pub(super) id: i64,
    pub(super) legal_case_id: i64,
    pub(super) client_contact_id: Option<i64>,
    pub(super) version: i32,
    pub(super) fee_kind: String,
    pub(super) amount_cents: Option<i64>,
    pub(super) success_bps: Option<i32>,
    pub(super) minimum_cents: Option<i64>,
    pub(super) contract_reference: LenientEncrypted<String>,
    pub(super) contract_reference_date: Option<String>,
    pub(super) contract_filed_on: Option<String>,
    pub(super) retention_clause: LenientEncrypted<String>,
    pub(super) effective_on: String,
    pub(super) supersedes_id: Option<i64>,
    pub(super) adds_to_previous: Option<bool>,
    pub(super) replaced_versions: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct FeeEvent {
    pub id: i64,
    pub legal_case_id: i64,
    pub case_reference: String,
    pub agreement_id: Option<i64>,
    pub event_kind: String,
    pub amount_cents: String,
    pub stage: String,
    pub recognition_on: String,
    pub client_contact_id: Option<i64>,
    pub opposing_contact_id: Option<i64>,
    pub responsible_membership_id: Option<i64>,
    pub receivable_title_id: Option<i64>,
    pub settlement_id: Option<i64>,
    /// The month or instalment that the amount stands for, in words; `None` while nobody said it.
    pub fee_target: Option<String>,
    pub titles: Vec<FeeEventTitle>,
}

#[derive(Debug, Serialize, FromRow)]
pub struct FeeEventTitle {
    pub id: i64,
    pub finance_title_id: i64,
    pub owner_kind: String,
    pub category_code: String,
    pub amount_cents: String,
    pub status: String,
    pub paid_cents: String,
    pub supersedes_id: Option<i64>,
    pub is_current: bool,
}

#[derive(FromRow)]
pub(super) struct StoredFeeEvent {
    pub(super) id: i64,
    pub(super) legal_case_id: i64,
    pub(super) case_reference: String,
    pub(super) agreement_id: Option<i64>,
    pub(super) event_kind: String,
    pub(super) amount_cents: String,
    pub(super) stage: String,
    pub(super) recognition_on: String,
    pub(super) client_contact_id: Option<i64>,
    pub(super) opposing_contact_id: Option<i64>,
    pub(super) responsible_membership_id: Option<i64>,
    pub(super) receivable_title_id: Option<i64>,
    pub(super) settlement_id: Option<i64>,
    pub(super) fee_target: Option<String>,
}

#[derive(Debug, Serialize, FromRow)]
pub struct FeeTransition {
    pub id: i64,
    pub event_id: i64,
    pub from_stage: Option<String>,
    pub to_stage: String,
    pub transitioned_on: String,
    pub evidence_reference: Option<String>,
}

#[derive(FromRow)]
pub(super) struct StoredTransition {
    pub(super) id: i64,
    pub(super) event_id: i64,
    pub(super) from_stage: Option<String>,
    pub(super) to_stage: String,
    pub(super) transitioned_on: String,
    pub(super) evidence_reference: LenientEncrypted<String>,
}

#[derive(Debug, Serialize, FromRow)]
pub struct SplitAgreement {
    pub id: i64,
    pub member_id: i64,
    pub member_name: String,
    pub vinculo: String,
    pub firm_bps: i32,
    pub lawyer_bps: i32,
    pub signed_reference: String,
    pub valid_from: String,
    pub valid_until: Option<String>,
}

#[derive(Debug, Serialize, FromRow)]
pub struct DistributionSummary {
    pub event_id: i64,
    pub legal_case_id: i64,
    pub case_reference: String,
    pub event_kind: String,
    pub stage: String,
    pub owner_kind: String,
    pub category_code: String,
    pub finance_title_id: Option<i64>,
    pub amount_cents: String,
    pub member_name: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct DestaqueRequest {
    pub id: i64,
    pub agreement_id: i64,
    pub event_id: i64,
    pub status: String,
    pub lifting_reference: String,
    pub ended_mandate_confirmed: bool,
    pub ended_mandate: bool,
    pub issuance_already_recorded: bool,
    pub issuance_already_recorded_confirmed: bool,
}

#[derive(FromRow)]
pub(super) struct StoredDestaqueRequest {
    pub(super) id: i64,
    pub(super) agreement_id: i64,
    pub(super) event_id: i64,
    pub(super) status: String,
    pub(super) lifting_reference: LenientEncrypted<String>,
    pub(super) ended_mandate_confirmed: bool,
    pub(super) ended_mandate: bool,
    pub(super) issuance_already_recorded: bool,
    pub(super) issuance_already_recorded_confirmed: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct DestaqueWarnings {
    pub ended_mandate: bool,
    pub issuance_already_recorded: bool,
}

#[derive(FromRow)]
pub(super) struct StoredSplit {
    pub(super) id: i64,
    pub(super) member_id: i64,
    pub(super) member_name: String,
    pub(super) vinculo: String,
    pub(super) firm_bps: i32,
    pub(super) lawyer_bps: i32,
    pub(super) signed_reference: LenientEncrypted<String>,
    pub(super) valid_from: String,
    pub(super) valid_until: Option<String>,
}

pub struct NewAgreement<'a> {
    pub case_id: i64,
    pub client_contact_id: Option<i64>,
    pub fee_kind: &'a str,
    pub amount_cents: Option<i64>,
    pub success_bps: Option<i32>,
    pub minimum_cents: Option<i64>,
    pub hourly_config_id: Option<i64>,
    pub contract_reference: Option<&'a str>,
    pub contract_reference_date: Option<&'a str>,
    pub contract_filed_on: Option<&'a str>,
    pub retention_clause: Option<&'a str>,
    pub effective_on: &'a str,
    /// Asked when the case has a monthly or fixed fee already.
    pub previous_fee: PreviousFee<'a>,
    pub membership_id: i64,
    pub actor_id: i64,
}

pub struct NewFeeEvent<'a> {
    pub case_id: i64,
    pub agreement_id: Option<i64>,
    pub kind: &'a str,
    pub amount_cents: i64,
    pub recognition_on: &'a str,
    /// [`EventTarget::code`](crate::services::fee_billing::EventTarget::code); asked for a contractual amount when the
    /// case has a monthly or fixed fee.
    pub fee_target: Option<&'a str>,
    pub client_contact_id: Option<i64>,
    pub opposing_contact_id: Option<i64>,
    pub responsible_membership_id: Option<i64>,
    pub evidence_reference: Option<&'a str>,
    pub membership_id: i64,
    pub actor_id: i64,
}

pub struct NewSplitAgreement<'a> {
    pub member_id: i64,
    pub firm_bps: i32,
    pub lawyer_bps: i32,
    pub signed_reference: &'a str,
    pub valid_from: &'a str,
    pub valid_until: Option<&'a str>,
    pub membership_id: i64,
    pub actor_id: i64,
}

pub struct NewReciprocal<'a> {
    pub case_id: i64,
    pub opposing_contact_id: i64,
    pub amount_to_firm_cents: i64,
    pub amount_from_client_cents: i64,
    pub recorded_on: &'a str,
    pub evidence_reference: Option<&'a str>,
    pub responsible_membership_id: Option<i64>,
    pub membership_id: i64,
    pub actor_id: i64,
}
