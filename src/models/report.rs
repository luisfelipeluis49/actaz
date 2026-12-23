//! Management reports (#73): who may open them, and their tabs. `services::reports` computes them.

/// Permission for every report tab (seeded; Administrator holds it).
pub const PERMISSION: &str = "relatorios.ver";
/// The Financeiro tab also needs the finance read permission.
pub const FINANCE_PERMISSION: &str = "finance.view";
/// The Taxa de êxito tab also needs the jurimetrics permission, since it shows the same aggregation (#71).
pub const JURIMETRICS_PERMISSION: &str = "jurimetria.ver";
/// Tabs in display order. `exito` is the Taxa de êxito tab (#71, ADR 0071).
pub const TABS: [&str; 6] = ["kpis", "tarefas", "financeiro", "conversao", "perdas", "exito"];
