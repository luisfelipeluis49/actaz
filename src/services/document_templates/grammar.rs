//! Merge-field grammar for templates and clauses (ADR 0066).
//!
//! Tokens, and nothing else:
//! - `{{campo}}`: a whitelisted merge field (see [`super::fields::FIELDS`]).
//! - `{{#se campo}} ... {{/se}}`: a conditional block, shown only when the field has a value. Nesting is capped.
//! - `{{clausula:<id>}}`: a clause reference, template bodies only. Clause bodies cannot reference clauses, so
//!   rendering never recurses.
//!
//! The parser is a single bounded pass that builds a flat AST. Rendering is a single pass too: substituted values
//! are written to the output and never parsed again, so a value that looks like a token stays literal.

use std::collections::{BTreeMap, BTreeSet};

use super::fields;

pub const MAX_SOURCE_BYTES: usize = 65_536;
pub const MAX_CLAUSE_BODY_BYTES: usize = 20_000;
pub const MAX_NODES: usize = 2_000;
pub const MAX_DEPTH: usize = 2;
pub const MAX_CLAUSE_REFS: usize = 50;
pub const MAX_VALUE_CHARS: usize = 2_000;
pub const MAX_OUTPUT_BYTES: usize = 512 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Context {
    Template,
    Clause,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    Text(String),
    Field(String),
    If { field: String, body: Vec<Node> },
    Clause(i64),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Parsed {
    pub nodes: Vec<Node>,
    /// Every merge field used, including those inside conditional blocks.
    pub fields: BTreeSet<String>,
    pub clause_refs: Vec<i64>,
}

/// A pt-BR message that the caller turns into a validation error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrammarError(pub String);

fn fail<T>(message: impl Into<String>) -> Result<T, GrammarError> {
    Err(GrammarError(message.into()))
}

/// Parses a template or clause body. Rejects anything outside the grammar instead of passing it through.
pub fn parse(source: &str, context: Context) -> Result<Parsed, GrammarError> {
    let limit = match context {
        Context::Template => MAX_SOURCE_BYTES,
        Context::Clause => MAX_CLAUSE_BODY_BYTES,
    };
    if source.trim().is_empty() {
        return fail("O texto do modelo não pode ficar vazio.");
    }
    if source.len() > limit {
        return fail("O texto excede o tamanho máximo permitido.");
    }

    let mut parser = Parser::default();
    let mut rest = source;
    while let Some(open) = rest.find("{{") {
        let text = &rest[..open];
        if !text.is_empty() {
            parser.push_node(Node::Text(text.to_string()))?;
        }
        let after_open = &rest[open + 2..];
        let Some(close) = after_open.find("}}") else {
            return fail("Marcador sem fechamento '}}'.");
        };
        parser.token(after_open[..close].trim(), context)?;
        rest = &after_open[close + 2..];
    }
    if !rest.is_empty() {
        parser.push_node(Node::Text(rest.to_string()))?;
    }
    parser.finish()
}

/// Single-pass parser state.
#[derive(Default)]
struct Parser {
    /// Each frame is an open conditional block: its field name and the nodes collected so far.
    frames: Vec<(String, Vec<Node>)>,
    root: Vec<Node>,
    parsed: Parsed,
    node_count: usize,
}

impl Parser {
    fn token(&mut self, token: &str, context: Context) -> Result<(), GrammarError> {
        if let Some(name) = token.strip_prefix("#se") {
            self.open_block(name)
        } else if token == "/se" {
            let Some((field, body)) = self.frames.pop() else {
                return fail("Bloco '{{/se}}' sem abertura correspondente.");
            };
            self.push_node(Node::If { field, body })
        } else if let Some(id) = token.strip_prefix("clausula:") {
            self.clause_ref(id, context)
        } else if token.is_empty() || token.contains('{') || token.contains('}') {
            fail("Marcador inválido.")
        } else {
            ensure_known_field(token)?;
            self.parsed.fields.insert(token.to_string());
            self.push_node(Node::Field(token.to_string()))
        }
    }

    fn open_block(&mut self, name: &str) -> Result<(), GrammarError> {
        if !name.starts_with(char::is_whitespace) {
            return fail("Use '{{#se campo}}' para abrir um bloco condicional.");
        }
        let field = name.trim();
        ensure_known_field(field)?;
        if self.frames.len() >= MAX_DEPTH {
            return fail("Blocos condicionais aninhados demais.");
        }
        self.parsed.fields.insert(field.to_string());
        self.frames.push((field.to_string(), Vec::new()));
        self.node_count += 1;
        Ok(())
    }

    fn clause_ref(&mut self, id: &str, context: Context) -> Result<(), GrammarError> {
        if context == Context::Clause {
            return fail("Cláusulas não podem referenciar outras cláusulas.");
        }
        let id: i64 = id
            .trim()
            .parse()
            .ok()
            .filter(|id| *id > 0)
            .ok_or_else(|| GrammarError("Referência de cláusula inválida.".to_string()))?;
        if self.parsed.clause_refs.len() >= MAX_CLAUSE_REFS {
            return fail("Modelo com cláusulas demais.");
        }
        self.parsed.clause_refs.push(id);
        self.push_node(Node::Clause(id))
    }

    fn push_node(&mut self, node: Node) -> Result<(), GrammarError> {
        self.node_count += 1;
        if self.node_count > MAX_NODES {
            return fail("Modelo com elementos demais.");
        }
        match self.frames.last_mut() {
            Some((_, body)) => body.push(node),
            None => self.root.push(node),
        }
        Ok(())
    }

    fn finish(mut self) -> Result<Parsed, GrammarError> {
        if !self.frames.is_empty() {
            return fail("Bloco '{{#se}}' sem fechamento '{{/se}}'.");
        }
        self.parsed.nodes = self.root;
        Ok(self.parsed)
    }
}

fn ensure_known_field(name: &str) -> Result<(), GrammarError> {
    if fields::is_known(name) {
        Ok(())
    } else {
        fail(format!("Campo de mesclagem desconhecido: {name}."))
    }
}

/// Merge-field values by field name. Only present, non-empty values count as resolved.
pub type Values = BTreeMap<String, String>;

/// Fields used by the nodes that have no value. Conditional fields are not required: an absent value hides the block.
pub fn missing_fields(nodes: &[Node], values: &Values) -> BTreeSet<String> {
    let mut missing = BTreeSet::new();
    collect_missing(nodes, values, &mut missing);
    missing
}

fn collect_missing(nodes: &[Node], values: &Values, missing: &mut BTreeSet<String>) {
    for node in nodes {
        match node {
            Node::Field(field) if !has_value(values, field) => {
                missing.insert(field.clone());
            }
            // A block whose condition has no value is hidden, so its fields are not required.
            Node::If { field, body } if has_value(values, field) => collect_missing(body, values, missing),
            _ => {}
        }
    }
}

fn has_value(values: &Values, field: &str) -> bool {
    values.get(field).is_some_and(|value| !value.is_empty())
}

/// Renders nodes to plain text. `clauses` maps pinned clause version ids to their parsed bodies. Clause bodies are
/// rendered without a clause map, so the render depth is bounded by the grammar.
pub fn render(nodes: &[Node], values: &Values, clauses: &BTreeMap<i64, Vec<Node>>) -> Result<String, GrammarError> {
    let mut out = String::new();
    render_into(nodes, values, clauses, &mut out)?;
    Ok(out)
}

fn render_into(
    nodes: &[Node],
    values: &Values,
    clauses: &BTreeMap<i64, Vec<Node>>,
    out: &mut String,
) -> Result<(), GrammarError> {
    for node in nodes {
        render_node(node, values, clauses, out)?;
        if out.len() > MAX_OUTPUT_BYTES {
            return fail("O documento gerado excede o tamanho máximo permitido.");
        }
    }
    Ok(())
}

fn render_node(
    node: &Node,
    values: &Values,
    clauses: &BTreeMap<i64, Vec<Node>>,
    out: &mut String,
) -> Result<(), GrammarError> {
    match node {
        Node::Text(text) => out.push_str(text),
        Node::Field(field) => out.extend(values.get(field).map(String::as_str)),
        Node::If { field, body } if has_value(values, field) => render_into(body, values, &BTreeMap::new(), out)?,
        Node::If { .. } => {}
        Node::Clause(id) => {
            let Some(body) = clauses.get(id) else {
                return fail("Cláusula referenciada não encontrada.");
            };
            render_into(body, values, &BTreeMap::new(), out)?;
        }
    }
    Ok(())
}

/// Cleans a value entered by a user or resolved from firm data: control characters become spaces, the length is
/// capped, and surrounding whitespace is dropped. Substituted values are never parsed again, so this is
/// hygiene, not the injection defence.
pub fn sanitize_value(raw: &str) -> Result<String, GrammarError> {
    let cleaned: String = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_string();
    if cleaned.chars().count() > MAX_VALUE_CHARS {
        return fail("Valor preenchido longo demais.");
    }
    Ok(cleaned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(pairs: &[(&str, &str)]) -> Values {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn parses_fields_conditionals_and_clause_refs() {
        let parsed = parse(
            "Cliente: {{cliente.nome}}. {{#se processo.numero}}Processo {{processo.numero}}.{{/se}} {{clausula:7}}",
            Context::Template,
        )
        .unwrap();
        assert!(parsed.fields.contains("cliente.nome"));
        assert!(parsed.fields.contains("processo.numero"));
        assert_eq!(parsed.clause_refs, vec![7]);
    }

    #[test]
    fn rejects_unknown_fields_and_bad_markers() {
        assert!(parse("{{campo.inexistente}}", Context::Template).is_err());
        assert!(parse("{{cliente.nome", Context::Template).is_err());
        assert!(parse("{{ {{cliente.nome}}", Context::Template).is_err());
        assert!(parse("{{}}", Context::Template).is_err());
        assert!(parse("   ", Context::Template).is_err());
    }

    #[test]
    fn rejects_unbalanced_conditionals() {
        assert!(parse("{{#se cliente.nome}}x", Context::Template).is_err());
        assert!(parse("x{{/se}}", Context::Template).is_err());
        assert!(parse("{{#secliente.nome}}x{{/se}}", Context::Template).is_err());
    }

    #[test]
    fn caps_nesting_depth() {
        let deep = "{{#se cliente.nome}}{{#se cliente.nome}}{{#se cliente.nome}}x{{/se}}{{/se}}{{/se}}";
        assert!(parse(deep, Context::Template).is_err());
        let ok = "{{#se cliente.nome}}{{#se cliente.nome}}x{{/se}}{{/se}}";
        assert!(parse(ok, Context::Template).is_ok());
    }

    #[test]
    fn clauses_cannot_reference_clauses() {
        assert!(parse("{{clausula:3}}", Context::Clause).is_err());
        assert!(parse("{{clausula:0}}", Context::Template).is_err());
        assert!(parse("{{clausula:abc}}", Context::Template).is_err());
    }

    #[test]
    fn caps_size_and_node_count() {
        let big = "a".repeat(MAX_SOURCE_BYTES + 1);
        assert!(parse(&big, Context::Template).is_err());
        let many = "{{cliente.nome}}".repeat(MAX_NODES + 1);
        assert!(parse(&many, Context::Template).is_err());
    }

    #[test]
    fn values_are_escaped_and_never_reparsed() {
        let parsed = parse("Nome: {{cliente.nome}}", Context::Template).unwrap();
        let vals = values(&[("cliente.nome", "{{processo.numero}} <script>")]);
        let out = render(&parsed.nodes, &vals, &BTreeMap::new()).unwrap();
        assert_eq!(out, "Nome: {{processo.numero}} <script>");
    }

    #[test]
    fn conditionals_hide_blocks_without_values() {
        let parsed = parse(
            "A{{#se processo.numero}} [{{processo.numero}}]{{/se}}B",
            Context::Template,
        )
        .unwrap();
        assert_eq!(render(&parsed.nodes, &Values::new(), &BTreeMap::new()).unwrap(), "AB");
        let vals = values(&[("processo.numero", "123")]);
        assert_eq!(render(&parsed.nodes, &vals, &BTreeMap::new()).unwrap(), "A [123]B");
    }

    #[test]
    fn lists_missing_fields_but_not_absent_conditionals() {
        let parsed = parse(
            "{{cliente.nome}}{{#se processo.numero}}{{processo.numero}}{{/se}}",
            Context::Template,
        )
        .unwrap();
        let missing = missing_fields(&parsed.nodes, &Values::new());
        assert_eq!(
            missing.into_iter().collect::<Vec<_>>(),
            vec!["cliente.nome".to_string()]
        );
    }

    #[test]
    fn sanitizes_control_characters_and_length() {
        assert_eq!(sanitize_value("  a\u{0}b\n ").unwrap(), "a b");
        assert!(sanitize_value(&"x".repeat(MAX_VALUE_CHARS + 1)).is_err());
    }

    #[test]
    fn clause_bodies_render_inline() {
        let clause = parse("Foro: {{processo.tribunal}}", Context::Clause).unwrap();
        let template = parse("Início {{clausula:9}} fim", Context::Template).unwrap();
        let mut clauses = BTreeMap::new();
        clauses.insert(9, clause.nodes);
        let vals = values(&[("processo.tribunal", "TJSP")]);
        assert_eq!(
            render(&template.nodes, &vals, &clauses).unwrap(),
            "Início Foro: TJSP fim"
        );
    }
}
