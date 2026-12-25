use laravel::db;
use laravel::model::create;
use laravel::validation::InvalidInput;
use serde::Serialize;
use serde_json::json;

use crate::models::{Permission, ProfilePermission, SodOverride, record_activity};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SodRule {
    FinanceTitleSettle,
    BankReconciliationMatch,
    TimesheetApprove,
    ProposalApprove,
    ClientFundsRelease,
    SecrecyLiftDecide,
    ErasureRequestDecide,
    DeadlineDoubleCheck,
    DocumentApprove,
}

#[derive(Clone, Debug, Serialize)]
pub struct SodRuleSpec {
    pub key: &'static str,
    pub title_pt: &'static str,
    pub description_pt: &'static str,
    pub refusal_pt: &'static str,
    pub left_permission: &'static str,
    pub right_permission: &'static str,
}

#[derive(Clone, Debug, Serialize)]
pub struct ProfileSodConflict {
    pub rule_key: &'static str,
    pub title_pt: &'static str,
    pub left_permission: &'static str,
    pub right_permission: &'static str,
}

impl SodRule {
    pub const ALL: &'static [SodRule] = &[
        Self::FinanceTitleSettle,
        Self::BankReconciliationMatch,
        Self::TimesheetApprove,
        Self::ProposalApprove,
        Self::ClientFundsRelease,
        Self::SecrecyLiftDecide,
        Self::ErasureRequestDecide,
        Self::DeadlineDoubleCheck,
        Self::DocumentApprove,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::FinanceTitleSettle => "finance_title_settle",
            Self::BankReconciliationMatch => "bank_reconciliation_match",
            Self::TimesheetApprove => "timesheet_approve",
            Self::ProposalApprove => "proposal_approve",
            Self::ClientFundsRelease => "client_funds_release",
            Self::SecrecyLiftDecide => "secrecy_lift_decide",
            Self::ErasureRequestDecide => "erasure_request_decide",
            Self::DeadlineDoubleCheck => "deadline_double_check",
            Self::DocumentApprove => "document_approve",
        }
    }

    pub const fn title_pt(self) -> &'static str {
        match self {
            Self::FinanceTitleSettle => "Lançamento e baixa de título financeiro",
            Self::BankReconciliationMatch => "Lançamento financeiro e conciliação bancária",
            Self::TimesheetApprove => "Registro e aprovação de horas",
            Self::ProposalApprove => "Elaboração e aprovação de proposta de honorários",
            Self::ClientFundsRelease => "Autorização e liberação de valores de cliente",
            Self::SecrecyLiftDecide => "Registro de levantamento e liberação de processo sigiloso",
            Self::ErasureRequestDecide => "Abertura e decisão de pedido de eliminação (LGPD)",
            Self::DeadlineDoubleCheck => "Protocolo e dupla checagem de prazo",
            Self::DocumentApprove => "Elaboração e aprovação de documento (GED)",
        }
    }

    pub const fn description_pt(self) -> &'static str {
        match self {
            Self::FinanceTitleSettle => {
                "Quem cadastra um título ou despesa financeira não pode ser quem efetua a baixa/pagamento."
            }
            Self::BankReconciliationMatch => {
                "Quem registra um lançamento financeiro não pode ser quem o concilia no extrato bancário."
            }
            Self::TimesheetApprove => "Quem lança horas trabalhadas não pode aprovar o próprio apontamento.",
            Self::ProposalApprove => "Quem elabora uma proposta de honorários não pode aprovar a própria proposta.",
            Self::ClientFundsRelease => {
                "Quem registra a autorização de retenção/repasse de valores de cliente não pode liberar a prestação de contas."
            }
            Self::SecrecyLiftDecide => {
                "Quem registra o levantamento do sigilo judicial não pode liberar o processo para todo o escritório."
            }
            Self::ErasureRequestDecide => {
                "Quem redige um pedido de eliminação de dados (LGPD) não pode decidir sobre ele."
            }
            Self::DeadlineDoubleCheck => {
                "Quem protocola o cumprimento de um prazo não pode realizar a dupla checagem do próprio protocolo."
            }
            Self::DocumentApprove => {
                "O autor de um rascunho de documento não pode ser seu único aprovador quando há outro membro habilitado."
            }
        }
    }

    pub const fn refusal_pt(self) -> &'static str {
        match self {
            Self::FinanceTitleSettle => {
                "Segregação de funções: quem cadastrou o título financeiro não pode efetuar a baixa."
            }
            Self::BankReconciliationMatch => {
                "Segregação de funções: quem registrou o lançamento não pode conciliá-lo no extrato."
            }
            Self::TimesheetApprove => {
                "Segregação de funções: quem lançou as horas não pode aprovar o próprio apontamento."
            }
            Self::ProposalApprove => "Segregação de funções: o autor da proposta de honorários não pode aprová-la.",
            Self::ClientFundsRelease => {
                "Segregação de funções: quem solicitou/autorizou o repasse de valores do cliente não pode liberá-lo."
            }
            Self::SecrecyLiftDecide => {
                "Segregação de funções: quem registrou o levantamento do sigilo não pode liberar o processo."
            }
            Self::ErasureRequestDecide => {
                "Segregação de funções: quem redigiu o pedido de eliminação não pode decidir sobre ele."
            }
            Self::DeadlineDoubleCheck => {
                "A conferência deve ser feita por outra pessoa: quem protocolou não pode conferir o próprio protocolo."
            }
            Self::DocumentApprove => {
                "Segregação de funções: o autor do rascunho não pode aprovar o próprio documento quando há outro aprovador no escritório."
            }
        }
    }

    pub const fn permission_pair(self) -> (&'static str, &'static str) {
        match self {
            Self::FinanceTitleSettle => ("expense.log", "finance.manage"),
            Self::BankReconciliationMatch => ("finance.manage", "adm.finances.manage"),
            Self::TimesheetApprove => ("timesheet.log", "timesheet.approve"),
            Self::ProposalApprove => ("crm.funnel.manage", "law.billing.manage"),
            Self::ClientFundsRelease => ("finance.manage", "law.billing.manage"),
            Self::SecrecyLiftDecide => ("law.cases.sealed.manage", "law.cases.all.view"),
            Self::ErasureRequestDecide => ("law.erasure_requests.manage", "law.cases.manage"),
            Self::DeadlineDoubleCheck => ("law.cases.manage", "law.deadlines.double_check"),
            Self::DocumentApprove => ("law.vault.manage", "documentos.gerir_ciclo"),
        }
    }

    pub const fn spec(self) -> SodRuleSpec {
        let (left_permission, right_permission) = self.permission_pair();
        SodRuleSpec {
            key: self.key(),
            title_pt: self.title_pt(),
            description_pt: self.description_pt(),
            refusal_pt: self.refusal_pt(),
            left_permission,
            right_permission,
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|rule| rule.key() == key)
    }
}

pub fn all_rule_specs() -> Vec<SodRuleSpec> {
    SodRule::ALL.iter().map(|rule| rule.spec()).collect()
}

pub fn profile_permission_conflicts(permission_keys: &[String]) -> Vec<ProfileSodConflict> {
    SodRule::ALL
        .iter()
        .filter_map(|rule| {
            let (left, right) = rule.permission_pair();
            if permission_keys.iter().any(|k| k == left) && permission_keys.iter().any(|k| k == right) {
                Some(ProfileSodConflict {
                    rule_key: rule.key(),
                    title_pt: rule.title_pt(),
                    left_permission: left,
                    right_permission: right,
                })
            } else {
                None
            }
        })
        .collect()
}

pub async fn profile_conflicts_for_profile(profile_id: i64) -> laravel::Result<Vec<ProfileSodConflict>> {
    let permission_ids = ProfilePermission::query()
        .filter(ProfilePermission::profile_id.eq(profile_id))
        .select_column(ProfilePermission::permission_id);
    let keys: Vec<String> = Permission::query()
        .filter(Permission::id.is_in(permission_ids))
        .get()
        .await?
        .into_iter()
        .map(|p| p.key)
        .collect();
    Ok(profile_permission_conflicts(&keys))
}

pub fn sod_field_error(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field.to_string(), message.to_string());
    errors.into()
}

/// Enforces `rule` when `actor_user_id == creator_user_id`, unless an active firm-level override exists.
pub async fn enforce(
    firm_id: i64,
    actor_user_id: i64,
    creator_user_id: Option<i64>,
    rule: SodRule,
    subject_type: &str,
    subject_id: i64,
) -> laravel::Result<()> {
    enforce_on_field(
        firm_id,
        actor_user_id,
        creator_user_id,
        rule,
        subject_type,
        subject_id,
        "sod",
    )
    .await
}

pub async fn enforce_on_field(
    firm_id: i64,
    actor_user_id: i64,
    creator_user_id: Option<i64>,
    rule: SodRule,
    subject_type: &str,
    subject_id: i64,
    field: &str,
) -> laravel::Result<()> {
    if creator_user_id != Some(actor_user_id) {
        return Ok(());
    }

    let rule_key = rule.key();
    let args = (firm_id, actor_user_id);
    if let Some(override_row) = active_override(firm_id, rule_key).await? {
        let subject = (subject_type, subject_id);
        return log_sod(
            args,
            "sod.override_used",
            subject,
            json!({"rule": rule_key, "override_id": override_row.id}),
        )
        .await;
    }
    log_sod(
        args,
        "sod.refused",
        (subject_type, subject_id),
        json!({"rule": rule_key}),
    )
    .await?;

    Err(sod_field_error(field, rule.refusal_pt()))
}

/// Whether an administrator of the firm relaxed the rule. It only answers: [`enforce`] is what allows and records.
pub async fn is_relaxed(firm_id: i64, rule: SodRule) -> laravel::Result<bool> {
    Ok(active_override(firm_id, rule.key()).await?.is_some())
}

async fn active_override(firm_id: i64, rule_key: &str) -> laravel::Result<Option<SodOverride>> {
    SodOverride::query()
        .filter(
            SodOverride::firm_id.eq(firm_id) & SodOverride::rule_key.eq(rule_key) & SodOverride::revoked_at.is_null(),
        )
        .first()
        .await
}

async fn log_sod(
    (firm_id, actor_user_id): (i64, i64),
    action: &str,
    (subject_type, subject_id): (&str, i64),
    metadata: serde_json::Value,
) -> laravel::Result<()> {
    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        action,
        Some(subject_type),
        Some(subject_id),
        metadata,
    )
    .await?;
    Ok(())
}

pub async fn relax_rule(
    firm_id: i64,
    actor_user_id: i64,
    rule: SodRule,
    justification: &str,
) -> laravel::Result<SodOverride> {
    let trimmed = validated_justification(justification)?;
    let rule_key = rule.key();
    let now = laravel::now();
    revoke_active(firm_id, actor_user_id, rule_key, &now).await?;

    let row = create!(SodOverride {
        firm_id,
        rule_key: rule_key.to_string(),
        justification: trimmed.to_string(),
        relaxed_by_user_id: actor_user_id,
        relaxed_at: now,
    })
    .await?;

    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "sod.rule_relaxed",
        Some("SodOverride"),
        Some(row.id),
        json!({
            "rule": rule_key,
            "override_id": row.id,
        }),
    )
    .await?;

    Ok(row)
}

fn validated_justification(justification: &str) -> laravel::Result<&str> {
    let trimmed = justification.trim();
    if trimmed.chars().count() < 10 {
        return Err(sod_field_error(
            "sod",
            "Informe uma justificativa com pelo menos 10 caracteres para flexibilizar a regra.",
        ));
    }
    Ok(trimmed)
}

async fn revoke_active(
    firm_id: i64,
    actor_user_id: i64,
    rule_key: &str,
    now: &laravel::time::ZonedDateTime,
) -> laravel::Result<()> {
    db::query!(
        "UPDATE sod_overrides SET revoked_at = {now}, revoked_by_user_id = {actor_user_id}
         WHERE firm_id = {firm_id} AND rule_key = {rule_key} AND revoked_at IS NULL"
    )
    .update()
    .await?;
    Ok(())
}

pub async fn restore_rule(firm_id: i64, actor_user_id: i64, rule: SodRule) -> laravel::Result<()> {
    let rule_key = rule.key();
    let now = laravel::now();
    let revoked_id = db::query!(
        "UPDATE sod_overrides SET revoked_at = {now}, revoked_by_user_id = {actor_user_id}
         WHERE firm_id = {firm_id} AND rule_key = {rule_key} AND revoked_at IS NULL
         RETURNING id"
    )
    .scalar::<i64>()
    .await?;

    if let Some(id) = revoked_id {
        record_activity(
            Some(firm_id),
            Some(actor_user_id),
            "sod.rule_restored",
            Some("SodOverride"),
            Some(id),
            json!({
                "rule": rule_key,
                "override_id": id,
            }),
        )
        .await?;
    }

    Ok(())
}

pub async fn active_overrides(firm_id: i64) -> laravel::Result<Vec<SodOverride>> {
    SodOverride::query()
        .filter(SodOverride::firm_id.eq(firm_id) & SodOverride::revoked_at.is_null())
        .order_by(SodOverride::id.asc())
        .get()
        .await
}
