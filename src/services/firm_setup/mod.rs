//! What a firm needs before its first member signs in (#486, ADR 0090).
//!
//! Triggers on `firms` already create the funnel, the finance categories, the rate bands and the tax profile. The rest
//! is here, once, for the seeder and for `firm:create`.

mod create;
mod identity;
mod invite_again;

use laravel::db;
use laravel::model::create;
use serde_json::json;

use crate::models::StagnationRule;

pub use create::{CreatedFirm, FirmRequest, InviteDelivery, create_firm};
pub use identity::normalize_domain;
pub use invite_again::{RightPerson, invite_administrator_again};

/// Alert for a case without movement, in days (#31). An administrator can change or delete the rule.
const FIRST_STAGNATION_DAYS: i32 = 60;

/// Adds the defaults that every firm keeps, old or new. Existing rows stay as they are, so the seeder repeats this for
/// all firms on each deploy.
pub async fn add_missing_defaults(firm_id: i64) -> laravel::Result<()> {
    db::query!("SELECT seed_finance_categories({firm_id})")
        .statement()
        .await?;
    db::query!(
        "INSERT INTO finance_categories (firm_id, code, name, nature)
         VALUES ({firm_id}, 'tarifas_bancarias', 'Tarifas bancárias', 'despesa')
         ON CONFLICT (firm_id, code) DO NOTHING"
    )
    .statement()
    .await?;
    add_intake_checklists(firm_id).await
}

async fn add_intake_checklists(firm_id: i64) -> laravel::Result<()> {
    let defaults = [
        (
            "basic_documents",
            "Documentos iniciais",
            json!([
                {"label": "Documentos pessoais (RG/CPF)", "required": true, "kind": "documento"},
                {"label": "Comprovante de residência", "required": true, "kind": "documento"},
                {"label": "Declaração de hipossuficiência (se aplicável)", "required": false, "kind": "documento"}
            ]),
        ),
        (
            "written_engagement",
            "Formalização do atendimento",
            json!([
                {"label": "Registro da conferência jurídica de partes, OAB, objeto e escopo", "required": true, "kind": "tarefa"},
                {"label": "Registro da conferência jurídica de honorários, pagamento, custos, acordo, sucumbência, reajuste e rescisão", "required": true, "kind": "tarefa"},
                {"label": "Contrato de honorários assinado", "required": true, "kind": "documento"},
                {"label": "Procuração assinada", "required": true, "kind": "documento"}
            ]),
        ),
    ];
    for (key, name, items) in defaults {
        db::query!(
            "INSERT INTO intake_checklist_templates (firm_id, name, items, seed_key)
             VALUES ({firm_id}, {name}, {items}, {key})
             ON CONFLICT (firm_id, seed_key) DO NOTHING"
        )
        .insert()
        .await?;
    }
    Ok(())
}

/// Turns the alerts for stalled cases on (#31). Only for a new firm: in an old one, a missing rule can be a decision of
/// its administrator, and a deploy must not bring it back.
pub async fn add_first_stagnation_rule(firm_id: i64) -> laravel::Result<()> {
    let exists = StagnationRule::query()
        .filter(StagnationRule::firm_id.eq(firm_id) & StagnationRule::practice_area.is_null())
        .exists()
        .await?;
    if !exists {
        create!(StagnationRule {
            firm_id: firm_id,
            practice_area: None::<String>,
            days: FIRST_STAGNATION_DAYS,
        })
        .await?;
    }
    Ok(())
}
