//! The catalogue itself: what every entry must have, whoever serves it (the assistant now, an MCP endpoint later).

use super::SubagentType;
use app::models::Permission;
use app::services::agent_runtime::find_fabricated_citations;
use app::services::agent_runtime::tools::{
    ToolEffect, catalog, find, list, read_only_tool_definitions_for, tool_definitions_for, tool_title,
};
use laravel::testing::prelude::*;
use serde_json::Value;
use std::collections::HashSet;

#[test]
fn names_are_unique_and_valid_for_mcp() {
    let mut names = HashSet::new();
    for spec in catalog() {
        assert!(names.insert(spec.name), "{} is declared twice", spec.name);
        assert!((1..=128).contains(&spec.name.len()), "{} has a bad length", spec.name);
        let valid = |c: char| c.is_ascii_alphanumeric() || "_-.".contains(c);
        assert!(spec.name.chars().all(valid), "{} has a bad character", spec.name);
    }
}

#[test]
fn every_allowlisted_name_resolves_and_every_tool_has_an_agent() {
    for agent in SubagentType::ALL {
        let names: HashSet<&str> = agent.allowed_tools().iter().copied().collect();
        assert_eq!(
            names.len(),
            agent.allowed_tools().len(),
            "{} lists a tool twice",
            agent.as_str()
        );
        for name in names {
            assert!(find(name).is_some(), "{} lists the unknown {name}", agent.as_str());
        }
    }
    let reachable = |name: &str| {
        SubagentType::ALL
            .iter()
            .any(|agent| agent.allowed_tools().contains(&name))
    };
    for spec in catalog() {
        assert!(reachable(spec.name), "no agent may use {}", spec.name);
    }
}

#[test]
fn every_tool_says_what_it_is() {
    for spec in catalog() {
        assert!(!spec.title.trim().is_empty(), "{} has no title", spec.name);
        assert!(!spec.description.trim().is_empty(), "{} has no description", spec.name);
        assert!(!spec.module.trim().is_empty(), "{} has no module", spec.name);
        assert_eq!(tool_title(spec.name), Some(spec.title));
    }
    assert_eq!(tool_title("ferramenta_inexistente"), None);
}

/// Gemini answers 400 to the whole request, whatever the question, when an object has no properties, a list does not say
/// what it holds or a value has no type. The fake provider accepts all three.
fn assert_complete(tool: &str, schema: &Value) {
    match schema["type"].as_str() {
        Some("object") => {
            let properties = schema["properties"].as_object().filter(|fields| !fields.is_empty());
            let properties = properties.unwrap_or_else(|| panic!("{tool} has an object without properties: {schema}"));
            properties.values().for_each(|field| assert_complete(tool, field));
        }
        Some("array") => assert_complete(tool, &schema["items"]),
        other => assert!(other.is_some(), "{tool} has a value without a type: {schema}"),
    }
}

#[test]
fn every_schema_is_an_object_gemini_accepts() {
    for spec in catalog() {
        let schema = (spec.input_schema)();
        assert_eq!(schema["type"], "object", "{}", spec.name);
        assert_complete(spec.name, &schema);
        let properties = schema["properties"].as_object().expect("properties");
        for required in schema["required"].as_array().into_iter().flatten() {
            let required = required.as_str().expect("a property name");
            assert!(
                properties.contains_key(required),
                "{} requires the unknown {required}",
                spec.name
            );
        }
        // The schema goes to Gemini as it is; see `ToolSpec::input_schema`.
        assert!(!schema.to_string().contains("additionalProperties"), "{}", spec.name);
    }
}

#[laravel::test]
async fn every_permission_in_the_catalogue_exists(_: Application) -> laravel::Result<()> {
    for spec in catalog() {
        let Some(key) = spec.permission else { continue };
        let known = Permission::query().filter(Permission::key.eq(key)).exists().await?;
        assert!(known, "{} asks for the unknown permission {key}", spec.name);
    }
    Ok(())
}

#[test]
fn agents_get_their_allowlist_and_read_only_runs_get_no_proposal() {
    for agent in SubagentType::ALL {
        let offered: Vec<String> = tool_definitions_for(agent).into_iter().map(|tool| tool.name).collect();
        assert_eq!(offered, agent.allowed_tools());
        for tool in read_only_tool_definitions_for(agent) {
            let effect = find(&tool.name).map(|spec| spec.effect);
            assert_eq!(effect, Some(ToolEffect::Read), "{} is not read-only", tool.name);
        }
    }
}

/// A source the tools name but the citation check does not know would let an invented one pass unnoticed.
#[test]
fn the_citation_check_knows_every_source_key() {
    let keys = [
        "processo",
        "prazo",
        "publicacao",
        "financeiro",
        "documento",
        "contato",
        "compromisso",
        "tarefa",
        "audiencia",
        "pericia",
        "titulo",
        "vencimento",
        "funil",
        "horas",
        "calculadora",
    ];
    for key in keys {
        let source = format!("{key}:7");
        let answer = format!("Conforme [{source}].");
        assert_eq!(find_fabricated_citations(&answer, &[]), [source.as_str()]);
        assert!(find_fabricated_citations(&answer, &[source]).is_empty());
    }
    let accented = "Conforme [título:7], [audiência:7] e [perícia:7].";
    assert_eq!(
        find_fabricated_citations(accented, &[]),
        ["audiencia:7", "pericia:7", "titulo:7"]
    );
}

/// AGENTS.md §5.5 and §5.6: whatever changes data is a proposal, and none of them touches a legal deadline.
#[test]
fn proposals_are_named_as_such_and_none_is_about_deadlines() {
    let proposals = list(|spec| spec.effect == ToolEffect::Propose);
    assert!(!proposals.is_empty());
    for spec in proposals {
        assert!(spec.name.starts_with("propose_"), "{}", spec.name);
        assert!(!spec.name.contains("deadline") && !spec.name.contains("prazo"));
        assert_ne!(spec.module, "prazos");
        assert!(spec.description.contains("requer aprovação humana"), "{}", spec.name);
    }
    for spec in list(|spec| spec.effect == ToolEffect::Read) {
        assert!(!spec.name.starts_with("propose_"), "{} only reads", spec.name);
    }
}
