use laravel::db::query;
use serde_json::json;

use crate::models::Firm;

pub async fn seed() -> laravel::Result<()> {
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
                {"label": "Registrar conferência jurídica de partes, OAB, objeto e escopo", "required": true, "kind": "tarefa"},
                {"label": "Registrar conferência jurídica de honorários, pagamento, custos, acordo, sucumbência, reajuste e rescisão", "required": true, "kind": "tarefa"},
                {"label": "Contrato de honorários assinado antes do início do trabalho", "required": true, "kind": "documento"},
                {"label": "Procuração assinada", "required": true, "kind": "documento"}
            ]),
        ),
    ];

    for firm in Firm::query().get().await? {
        for &(key, name, ref items) in &defaults {
            query!(
                "INSERT INTO intake_checklist_templates (firm_id, name, items, seed_key)
                VALUES ({firm.id}, {name}, {items}, {key})
                ON CONFLICT (firm_id, seed_key) DO NOTHING"
            )
            .insert()
            .await?;
        }
    }
    Ok(())
}
