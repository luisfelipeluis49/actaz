//! Neutral starter clauses and two starter templates in pt-BR (ADR 0066).
//!
//! The content is a starting point, not legal advice. Every starter item is titled "Modelo inicial", and its change
//! note says "modelo inicial: revisar antes do uso". Loading is idempotent: items with the same title are skipped.

use std::collections::BTreeMap;

use laravel::db;

use crate::services::document_templates::versioning::{self, ClauseInput, TemplateInput};

pub const STARTER_NOTE: &str = "modelo inicial: revisar antes do uso";
const PREFIX: &str = "Modelo inicial: ";

struct StarterClause {
    slug: &'static str,
    category: &'static str,
    title: &'static str,
    body: &'static str,
}

struct StarterTemplate {
    name: &'static str,
    document_type: &'static str,
    source: &'static str,
}

const CLAUSES: &[StarterClause] = &[
    StarterClause {
        slug: "FORO",
        category: "foro",
        title: "Foro",
        body: "Fica eleito o foro da comarca de domicílio do CONTRATANTE para dirimir quaisquer questões decorrentes deste instrumento, com renúncia a qualquer outro, por mais privilegiado que seja.",
    },
    StarterClause {
        slug: "HONORARIOS",
        category: "honorarios",
        title: "Honorários contratados",
        body: "Pelos serviços contratados, o CONTRATANTE pagará ao CONTRATADO os honorários de {{honorarios.contratados}}, nas condições pactuadas em instrumento próprio.",
    },
    StarterClause {
        slug: "CONFIDENCIALIDADE",
        category: "confidencialidade",
        title: "Sigilo das informações",
        body: "As partes obrigam-se a manter sigilo sobre as informações trocadas em razão deste instrumento, salvo quando a divulgação for exigida por lei ou por autoridade competente.",
    },
    StarterClause {
        slug: "LGPD",
        category: "lgpd",
        title: "Proteção de dados pessoais",
        body: "O tratamento de dados pessoais observará a Lei nº 13.709/2018 (LGPD) e será limitado às finalidades deste instrumento.",
    },
    StarterClause {
        slug: "PODERES",
        category: "procuracao",
        title: "Poderes da cláusula ad judicia",
        body: "O outorgado fica investido dos poderes da cláusula ad judicia, nos termos do art. 105 do Código de Processo Civil, para atuar no processo indicado, podendo praticar os atos necessários ao seu fiel cumprimento.",
    },
];

const TEMPLATES: &[StarterTemplate] = &[
    StarterTemplate {
        name: "Procuração ad judicia (simples)",
        document_type: "power_of_attorney",
        source: "[Modelo inicial: revisar antes do uso]

PROCURAÇÃO AD JUDICIA

OUTORGANTE: {{cliente.nome}}, inscrito(a) no CPF/CNPJ nº {{cliente.documento}}, residente e domiciliado(a) em {{cliente.endereco}}.

OUTORGADO: {{advogado.nome}}, inscrito(a) na {{advogado.oab}}, integrante de {{escritorio.nome}}, com endereço em {{escritorio.endereco}}.

{{clausula:PODERES}}

{{#se processo.numero}}Processo nº {{processo.numero}}{{/se}}{{#se processo.tribunal}}, em trâmite perante {{processo.tribunal}}{{/se}}.

{{clausula:LGPD}}

Local e data: ____________________, {{data.hoje}}.

____________________________________
{{cliente.nome}}",
    },
    StarterTemplate {
        name: "Contrato de honorários advocatícios",
        document_type: "contract",
        source: "[Modelo inicial: revisar antes do uso]

CONTRATO DE HONORÁRIOS ADVOCATÍCIOS

CONTRATANTE: {{cliente.nome}}, inscrito(a) no CPF/CNPJ nº {{cliente.documento}}, com endereço em {{cliente.endereco}}.

CONTRATADO: {{escritorio.nome}}, inscrito(a) na {{escritorio.oab}}, com sede em {{escritorio.endereco}}, CNPJ {{escritorio.cnpj}}.

OBJETO: prestação de serviços advocatícios{{#se processo.numero}} relativos ao processo nº {{processo.numero}}{{/se}}{{#se processo.tribunal}}, em trâmite perante {{processo.tribunal}}{{/se}}.

{{clausula:HONORARIOS}}

{{clausula:CONFIDENCIALIDADE}}

{{clausula:LGPD}}

{{clausula:FORO}}

Local e data: ____________________, {{data.hoje}}.

____________________________________
{{escritorio.nome}}",
    },
];

#[derive(Debug, Default, PartialEq, Eq)]
pub struct StarterReport {
    pub clauses_created: u32,
    pub templates_created: u32,
}

/// Loads the starter clauses and templates for a firm. Items whose title or name already exists are skipped.
pub async fn load(firm_id: i64, actor_id: i64) -> laravel::Result<StarterReport> {
    let mut report = StarterReport::default();
    let mut clause_ids: BTreeMap<&'static str, i64> = BTreeMap::new();

    for clause in CLAUSES {
        let title = format!("{PREFIX}{}", clause.title);
        let id = match existing_clause(firm_id, &title).await? {
            Some(existing) => existing,
            None => {
                report.clauses_created += 1;
                create_clause(firm_id, actor_id, clause, &title).await?
            }
        };
        clause_ids.insert(clause.slug, id);
    }

    for template in TEMPLATES {
        let name = format!("{PREFIX}{}", template.name);
        if existing_template(firm_id, &name).await? {
            continue;
        }
        create_template(firm_id, actor_id, template, &name, &clause_ids).await?;
        report.templates_created += 1;
    }

    Ok(report)
}

async fn create_clause(firm_id: i64, actor_id: i64, clause: &StarterClause, title: &str) -> laravel::Result<i64> {
    let input = ClauseInput {
        category: clause.category,
        title,
        tags: "modelo inicial",
        applies_to: None,
        body: clause.body,
        change_note: Some(STARTER_NOTE),
    };
    versioning::create_clause(firm_id, actor_id, input).await
}

/// Creates the template with the clause slugs in its source replaced by the firm's clause ids.
async fn create_template(
    firm_id: i64,
    actor_id: i64,
    template: &StarterTemplate,
    name: &str,
    clause_ids: &BTreeMap<&'static str, i64>,
) -> laravel::Result<()> {
    let mut source = template.source.to_string();
    for (slug, id) in clause_ids {
        source = source.replace(&format!("{{{{clausula:{slug}}}}}"), &format!("{{{{clausula:{id}}}}}"));
    }
    let input = TemplateInput {
        name,
        document_type: template.document_type,
        restricted: false,
        source: &source,
        change_note: Some(STARTER_NOTE),
    };
    versioning::create_template(firm_id, actor_id, input).await?;
    Ok(())
}

async fn existing_clause(firm_id: i64, title: &str) -> laravel::Result<Option<i64>> {
    let title = title.to_string();
    db::query!("SELECT id FROM document_clauses WHERE firm_id = {firm_id} AND title = {title} ORDER BY id LIMIT 1")
        .scalar::<i64>()
        .await
}

async fn existing_template(firm_id: i64, name: &str) -> laravel::Result<bool> {
    let name = name.to_string();
    let found =
        db::query!("SELECT id FROM document_templates WHERE firm_id = {firm_id} AND name = {name} ORDER BY id LIMIT 1")
            .scalar::<i64>()
            .await?;
    Ok(found.is_some())
}
