use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct ScopeDescriptor {
    pub key: &'static str,
    pub required_permission: &'static str,
    pub label_pt: &'static str,
    pub description_pt: &'static str,
}

pub const MCP_READ_SCOPE: &str = "mcp:read";

/// View permissions used by read-only assistant tools exposed over MCP (#397).
/// Holding at least one allows minting a `mcp:read` PAT; every `tools/list` and `tools/call`
/// still enforces the token owner's live per-tool RBAC permissions dynamically.
pub const MCP_READ_PERMISSIONS: &[&str] = &[
    "law.cases.view",
    "law.publications.view",
    "agenda.view",
    "timesheet.log",
    "crm.contacts.view",
    "law.vault.view",
    "conectores.usar",
    "modelos.usar",
    "modelos.gerir",
    "calculadoras.usar",
    "finance.view",
    "lgpd.gerir",
];

/// All scopes supported by Personal Access Tokens. Every scope maps strictly to an existing RBAC
/// permission; token management, password changes, and 2FA actions are never exposed as PAT scopes.
pub const ALL_SCOPES: &[ScopeDescriptor] = &[
    ScopeDescriptor {
        key: "cases:read",
        required_permission: "law.cases.view",
        label_pt: "Processos (leitura)",
        description_pt: "Listar e consultar processos não sigilosos do escritório.",
    },
    ScopeDescriptor {
        key: "deadlines:read",
        required_permission: "law.cases.view",
        label_pt: "Prazos (leitura)",
        description_pt: "Consultar prazos vinculados a processos não sigilosos.",
    },
    ScopeDescriptor {
        key: "contacts:read",
        required_permission: "crm.contacts.view",
        label_pt: "Contatos (leitura)",
        description_pt: "Listar dados básicos de leads e clientes não anonimizados.",
    },
    ScopeDescriptor {
        key: "hearings:read",
        required_permission: "law.cases.view",
        label_pt: "Audiências (leitura)",
        description_pt: "Consultar audiências de processos não sigilosos.",
    },
    ScopeDescriptor {
        key: "webhooks:manage",
        required_permission: "adm.users.manage",
        label_pt: "Webhooks (gestão)",
        description_pt: "Identificação administrativa para integrações de webhook.",
    },
    ScopeDescriptor {
        key: MCP_READ_SCOPE,
        required_permission: "mcp.read",
        label_pt: "Servidor MCP (somente leitura)",
        description_pt: "Conectar clientes de IA externos às ferramentas de leitura do assistente, respeitando suas permissões (nunca processos sigilosos).",
    },
];

#[derive(Debug, PartialEq, Eq)]
pub enum ScopeValidationError {
    Invalid(String),
    Forbidden(String),
}

pub fn find_scope(scope: &str) -> Option<&'static ScopeDescriptor> {
    ALL_SCOPES.iter().find(|descriptor| descriptor.key == scope)
}

pub fn required_permission(scope: &str) -> Option<&'static str> {
    find_scope(scope).map(|descriptor| descriptor.required_permission)
}

fn scope_permitted(descriptor: &ScopeDescriptor, user_permissions: &[String]) -> bool {
    if descriptor.key == MCP_READ_SCOPE {
        return user_permissions
            .iter()
            .any(|p| MCP_READ_PERMISSIONS.contains(&p.as_str()));
    }
    user_permissions.iter().any(|p| p == descriptor.required_permission)
}

pub fn available_scopes_for_permissions(user_permissions: &[String]) -> Vec<ScopeDescriptor> {
    ALL_SCOPES
        .iter()
        .filter(|descriptor| scope_permitted(descriptor, user_permissions))
        .cloned()
        .collect()
}

pub fn effective_scopes(token_scopes: &[String], user_permissions: &[String]) -> Vec<String> {
    ALL_SCOPES
        .iter()
        .filter(|descriptor| {
            token_scopes.iter().any(|s| s == descriptor.key) && scope_permitted(descriptor, user_permissions)
        })
        .map(|descriptor| descriptor.key.to_string())
        .collect()
}

pub fn validate_requested_scopes(
    requested: &[String],
    user_permissions: &[String],
) -> Result<Vec<String>, ScopeValidationError> {
    if requested.is_empty() {
        return Err(ScopeValidationError::Invalid(
            "Selecione ao menos um escopo para o token.".to_string(),
        ));
    }
    for raw in requested {
        let scope = raw.trim();
        let Some(descriptor) = find_scope(scope) else {
            return Err(ScopeValidationError::Invalid(format!("Escopo desconhecido: {scope}.")));
        };
        if !scope_permitted(descriptor, user_permissions) {
            return Err(ScopeValidationError::Forbidden(scope.to_string()));
        }
    }
    let normalized: Vec<String> = requested.iter().map(|s| s.trim().to_string()).collect();
    Ok(effective_scopes(&normalized, user_permissions))
}
