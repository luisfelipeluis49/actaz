//! Vencimentos: documents, contracts and obligations with a due date (ADR 0067). They are not procedural deadlines.

use std::collections::HashMap;

use laravel::db::FromRow;
use laravel::time::ToSpan;
use laravel::time::civil::Date;

use crate::models::document_obligation::DocumentObligationPolicy;
use crate::models::rag_chunk::SOURCE_VAULT_DOCUMENT;
use crate::models::{LEVEL_SIGILOSO, VaultDocument};
use crate::services::agent_runtime::case_context::visible_case_titles;
use crate::services::document_obligations::{ObligationView, views_for};
use crate::support::lenient_encrypted::outside;
use crate::support::local_time::local_today;

use super::*;

const DEFAULT_DAYS: i64 = 30;
const MAX_DAYS: i64 = 180;
const MAX_LISTED: usize = 30;

pub(super) const TOOLS: &[ToolSpec] = &[ToolSpec {
    name: "listar_vencimentos",
    title: "Consultando os vencimentos de documentos",
    description: "Lista os vencimentos em aberto de documentos, contratos, procurações, certidões e obrigações nos \
                  próximos dias, e também os já vencidos. Não são prazos processuais.",
    input_schema: obligations_schema,
    effect: ToolEffect::Read,
    permission: None,
    module: "vencimentos",
    run: |ctx, args| Box::pin(obligations(ctx, args)),
}];

fn obligations_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "days": { "type": "integer", "description": "Quantos dias à frente consultar, de 1 a 180 (padrão 30)" }
        }
    })
}

/// The module has no permission of its own: each row follows its case, its document or its responsible member.
async fn obligations(ctx: &ToolContext<'_>, args: &Value) -> ToolResult {
    if !DocumentObligationPolicy::view_any(ctx.user, ctx.firm_id).await {
        return Err(denied_output("Somente membros ativos do escritório consultam os vencimentos.").into());
    }
    let days = int_arg(args, "days").unwrap_or(DEFAULT_DAYS);
    if !(1..=MAX_DAYS).contains(&days) {
        return Err(error_output(&format!("Informe days entre 1 e {MAX_DAYS}.")).into());
    }
    let today = local_today()?;
    let until = today.saturating_add(days.days());
    let mut due = views_for(ctx.user, ctx.firm_id).await?;
    due.retain(|row| row.is_open() && row.due_on <= until);

    let restrictions = Restrictions::load(ctx, &due).await?;
    let (open, restricted): (Vec<_>, Vec<_>) = due.iter().partition(|row| restrictions.allow(row));
    let mut output = ToolExecutionOutput::bare("ok", Value::Null);
    let mut entries = Vec::new();
    for row in open.iter().take(MAX_LISTED) {
        entries.push(restrictions.entry(row, today, ctx.user.id));
        output.citations.push(obligation_citation(row));
        output.touched_case_ids.extend(restrictions.cases_of(row));
        output.touched_sources.extend(restrictions.sources_of(row));
    }
    cases::append_case_citations(
        &mut output.citations,
        open.iter().take(MAX_LISTED).filter_map(|row| row.legal_case_id),
        &restrictions.case_titles,
    );
    output.result = json!({
        "today": today.to_string(),
        "until": until.to_string(),
        "total": open.len(),
        "truncated": open.len() > entries.len(),
        "obligations": entries,
        "restricted_count": if ctx.unsealed_only { 0 } else { restricted.len() },
        "note": "restricted_count são vencimentos de processos ou documentos restritos, que devem ser consultados na \
                 página Vencimentos.",
    });
    Ok(output)
}

#[derive(FromRow)]
struct LinkedDocument {
    id: i64,
    legal_case_id: Option<i64>,
    confidentiality_level: String,
}

/// What decides whether a row may be described: its case, and the case and the level of its document. An obligation may
/// name a document of a case without naming the case.
struct Restrictions {
    case_titles: HashMap<i64, Option<String>>,
    documents: HashMap<i64, LinkedDocument>,
}

impl Restrictions {
    async fn load(ctx: &ToolContext<'_>, rows: &[ObligationView]) -> laravel::Result<Self> {
        let document_ids: Vec<i64> = rows.iter().filter_map(|row| row.vault_document_id).collect();
        let documents = db::table("vault_documents")
            .select(["id", "legal_case_id", "confidentiality_level"])
            .filter(VaultDocument::firm_id.eq(ctx.firm_id) & VaultDocument::id.is_in(document_ids))
            .get::<LinkedDocument>()
            .await?;
        let of_rows = rows.iter().filter_map(|row| row.legal_case_id);
        let of_documents = documents.iter().filter_map(|document| document.legal_case_id);
        let case_ids: Vec<i64> = of_rows.chain(of_documents).collect();
        Ok(Self {
            case_titles: visible_case_titles(ctx.user, ctx.firm_id, Some(&case_ids)).await?,
            documents: documents.into_iter().map(|document| (document.id, document)).collect(),
        })
    }

    fn allow(&self, row: &ObligationView) -> bool {
        let may_describe = |document: &LinkedDocument| {
            document.confidentiality_level != LEVEL_SIGILOSO && self.is_open(document.legal_case_id)
        };
        let document_allows = row.vault_document_id.is_none() || self.document_of(row).is_some_and(may_describe);
        self.is_open(row.legal_case_id) && document_allows
    }

    /// Without a case there is nothing to hide.
    fn is_open(&self, case_id: Option<i64>) -> bool {
        case_id.is_none_or(|id| self.case_titles.get(&id).is_some_and(Option::is_some))
    }

    fn document_of(&self, row: &ObligationView) -> Option<&LinkedDocument> {
        row.vault_document_id.and_then(|id| self.documents.get(&id))
    }

    /// The row's case and its document's: sealing either one reaches what was read here.
    fn cases_of(&self, row: &ObligationView) -> impl Iterator<Item = i64> {
        let of_document = self.document_of(row).and_then(|document| document.legal_case_id);
        row.legal_case_id.into_iter().chain(of_document)
    }

    /// Erasing the contact or the document replaces the title of its obligations, so what was read of them goes too.
    fn sources_of(&self, row: &ObligationView) -> impl Iterator<Item = (String, i64, Option<i64>)> {
        let document = self
            .document_of(row)
            .map(|document| (SOURCE_VAULT_DOCUMENT.to_string(), document.id, document.legal_case_id));
        row.contact_id.map(crm::contact_source).into_iter().chain(document)
    }

    fn entry(&self, row: &ObligationView, today: Date, user_id: i64) -> Value {
        json!({
            "source_ref": format!("vencimento:{}", row.id),
            "id": row.id,
            "kind": row.kind_label,
            "title": title_of(row),
            "due_on": row.due_on.to_string(),
            "overdue": row.due_on < today,
            "assigned_to_user": row.responsible_user_id == Some(user_id),
            "legal_case_id": row.legal_case_id,
            "case_title": row.legal_case_id.and_then(|id| self.case_titles.get(&id)),
        })
    }
}

fn title_of(row: &ObligationView) -> String {
    outside(row.title.clone(), "sem título")
}

fn obligation_citation(row: &ObligationView) -> ToolCitation {
    ToolCitation::internal(
        format!("vencimento:{}", row.id),
        "vencimento",
        row.id,
        format!("{}: {}", row.kind_label, title_of(row)),
        "/erp/juridico/vencimentos".to_string(),
    )
}
