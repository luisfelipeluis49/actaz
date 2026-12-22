//! The tool catalogue (#393): one [`ToolSpec`] per tool, declared by the file of the ERP module it covers.
//!
//! The assistant calls it in process, and it is the core of ActaZ's own MCP server. To add a tool, write its handler and
//! its spec in the module's file, then name it in the allowlist of the agents that may use it (`registry.rs`).

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use super::*;

/// What a tool may do. No tool changes the firm's data by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolEffect {
    /// Returns data.
    Read,
    /// Records a proposal; the action runs only after a person approves it (AGENTS.md §5.6).
    Propose,
}

/// Who calls a tool, for which run, and what the tools that leave the database need.
pub struct ToolContext<'a> {
    pub user: &'a User,
    pub firm_id: i64,
    pub run_id: i64,
    pub subtask_id: i64,
    pub agent_type: SubagentType,
    /// The case the run is linked to.
    pub default_case_id: Option<i64>,
    pub provider: &'a dyn LlmProvider,
    pub embedding_model: &'a str,
    pub connector_transport: Option<Arc<dyn ConnectorTransport>>,
    /// When true (MCP server, #397), sealed cases are unconditionally excluded and return uniform not-found.
    pub unsealed_only: bool,
}

impl ToolContext<'_> {
    /// The case the call names, else the one the run is linked to.
    pub fn case_id(&self, args: &Value) -> Option<i64> {
        int_arg(args, "legal_case_id").or(self.default_case_id)
    }
}

/// Why a handler stopped before its normal result.
pub enum ToolStop {
    /// An answer for the caller: a refusal, a bad argument, a hidden record. The run goes on.
    Answer(Box<ToolExecutionOutput>),
    /// A failure of ours; it ends the subtask.
    Failure(laravel::Error),
}

impl From<ToolExecutionOutput> for ToolStop {
    fn from(output: ToolExecutionOutput) -> Self {
        Self::Answer(Box::new(output))
    }
}

impl From<laravel::Error> for ToolStop {
    fn from(error: laravel::Error) -> Self {
        Self::Failure(error)
    }
}

pub type ToolResult = Result<ToolExecutionOutput, ToolStop>;
pub type ToolFuture<'a> = Pin<Box<dyn Future<Output = ToolResult> + Send + 'a>>;

pub struct ToolSpec {
    pub name: &'static str,
    /// Shown to the user while the tool runs (pt-BR).
    pub title: &'static str,
    /// Tells the model what the tool does and when to use it.
    pub description: &'static str,
    /// JSON Schema of the arguments. It goes to Gemini as it is, so it leaves out what that API may refuse:
    /// `additionalProperties` and objects without properties. A tool therefore has at least one argument.
    pub input_schema: fn() -> Value,
    pub effect: ToolEffect,
    /// The permission a listing asks for before offering the tool. The handler makes the real check.
    pub permission: Option<&'static str>,
    /// The ERP module the tool belongs to.
    pub module: &'static str,
    pub run: for<'a> fn(&'a ToolContext<'a>, &'a Value) -> ToolFuture<'a>,
}

const MODULES: &[&[ToolSpec]] = &[
    cases::TOOLS,
    deadlines::TOOLS,
    court_events::TOOLS,
    publications::TOOLS,
    stalled_cases::TOOLS,
    agenda::TOOLS,
    timesheets::TOOLS,
    crm::TOOLS,
    funnel::TOOLS,
    documents::TOOLS,
    obligations::TOOLS,
    external_files::TOOLS,
    templates::TOOLS,
    authority::TOOLS,
    legislation::TOOLS,
    memory::TOOLS,
    calculators::TOOLS,
    finance::TOOLS,
    lgpd::TOOLS,
];

/// Every tool, module by module.
pub fn catalog() -> impl Iterator<Item = &'static ToolSpec> {
    MODULES.iter().flat_map(|tools| tools.iter())
}

pub fn find(name: &str) -> Option<&'static ToolSpec> {
    catalog().find(|spec| spec.name == name)
}

/// What the user reads while the tool runs.
pub fn tool_title(name: &str) -> Option<&'static str> {
    find(name).map(|spec| spec.title)
}

/// The tools `filter` accepts, in catalogue order.
pub fn list(filter: impl Fn(&ToolSpec) -> bool) -> Vec<&'static ToolSpec> {
    catalog().filter(|spec| filter(spec)).collect()
}

/// Runs a tool. Whether this caller may use it, and the record of the call, are the caller's part
/// (see `execute_tool_with_mode_and_connector`).
pub async fn call(ctx: &ToolContext<'_>, name: &str, args: &Value) -> laravel::Result<ToolExecutionOutput> {
    let Some(spec) = find(name) else {
        return Ok(error_output("Ferramenta desconhecida."));
    };
    match (spec.run)(ctx, args).await {
        Ok(output) => Ok(output),
        Err(ToolStop::Answer(output)) => Ok(*output),
        Err(ToolStop::Failure(error)) => Err(error),
    }
}
