/** Props of `Erp/Adm/PublicApi`, mirroring src/http/handlers/adm/public_api.rs. Timestamps are epoch seconds. */

export interface ScopeOption {
    key: string;
    required_permission?: string;
    label_pt: string;
    description_pt: string;
}

export interface EventOption {
    key: string;
    resource_type?: string;
    label_pt: string;
    description_pt: string;
}

export interface TokenRow {
    id: number;
    user_id: number;
    name: string;
    token_prefix: string;
    scopes: string[];
    expires_at: number;
    last_used_at: number | null;
    revoked_at: number | null;
    created_at: number;
    is_owner: boolean;
}

export interface WebhookRow {
    id: number;
    name: string;
    url: string;
    events: string[];
    active: boolean;
    previous_secret_expires_at: number | null;
    created_at: number;
    updated_at: number;
}

export interface DeliveryRow {
    id: number;
    webhook_id: number;
    event_name: string;
    delivery_id: string;
    status: string;
    attempts: number;
    max_attempts: number;
    next_attempt_at: number;
    last_http_status: number | null;
    last_error: string | null;
    delivered_at: number | null;
    created_at: number;
}

export interface McpServerProp {
    enabled: boolean;
    enabled_at: number | null;
    enabled_by_name: string | null;
    can_manage: boolean;
    endpoint_path: string;
    scope_key: string;
    read_tool_count: number;
}

export interface PublicApiProps {
    can_manage_webhooks: boolean;
    mcp: McpServerProp;
    tokens: TokenRow[];
    available_scopes: ScopeOption[];
    webhooks: WebhookRow[];
    available_events: EventOption[];
    recent_deliveries: DeliveryRow[];
    revealed_token: string | null;
    revealed_webhook_secret: string | null;
}

export type FieldErrors = Record<string, string>;
