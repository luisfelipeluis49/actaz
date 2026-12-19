use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct ScopeDescriptor {
    pub key: &'static str,
    pub required_permission: &'static str,
    pub label_pt: &'static str,
    pub description_pt: &'static str,
}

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
];

#[derive(Debug, PartialEq, Eq)]
pub enum ScopeValidationError {
    Invalid(String),
    Forbidden(String),
}

pub fn required_permission(scope: &str) -> Option<&'static str> {
    ALL_SCOPES
        .iter()
        .find(|descriptor| descriptor.key == scope)
        .map(|descriptor| descriptor.required_permission)
}

pub fn available_scopes_for_permissions(user_permissions: &[String]) -> Vec<ScopeDescriptor> {
    ALL_SCOPES
        .iter()
        .filter(|descriptor| user_permissions.iter().any(|p| p == descriptor.required_permission))
        .cloned()
        .collect()
}

pub fn effective_scopes(token_scopes: &[String], user_permissions: &[String]) -> Vec<String> {
    ALL_SCOPES
        .iter()
        .filter(|descriptor| {
            token_scopes.iter().any(|s| s == descriptor.key)
                && user_permissions.iter().any(|p| p == descriptor.required_permission)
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
        let Some(permission) = required_permission(scope) else {
            return Err(ScopeValidationError::Invalid(format!("Escopo desconhecido: {scope}.")));
        };
        if !user_permissions.iter().any(|p| p == permission) {
            return Err(ScopeValidationError::Forbidden(scope.to_string()));
        }
    }
    let normalized: Vec<String> = requested.iter().map(|s| s.trim().to_string()).collect();
    Ok(effective_scopes(&normalized, user_permissions))
}
