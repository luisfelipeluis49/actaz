/** Shared shapes of the CRM WhatsApp inbox props (handlers/erp/whatsapp.rs) and small helpers. */

export interface ThreadItem {
    id: number;
    contact_id: number | null;
    display_name: string;
    phone: string;
    window_open: boolean;
    window_expires_at: number | null;
    opted_in: boolean;
    opted_in_at: number | null;
    opted_out: boolean;
    opted_out_at: number | null;
    needs_human_attention: boolean;
    /** Only of the open conversation: its number is no longer the phone of the contact. */
    number_left?: boolean;
    last_message_at: number | null;
}

export type MediaStatus = 'stored' | 'rejected' | 'failed';

export interface MessageItem {
    id: number;
    direction: 'inbound' | 'outbound';
    message_type: string;
    sender_kind: 'contact' | 'assistant' | 'staff' | 'system';
    sender_user_name: string | null;
    body: string;
    template_name: string | null;
    vault_document_id: number | null;
    media_mime_type: string | null;
    media_status: MediaStatus | null;
    media_download_url: string | null;
    event_timestamp: number;
    delivery_status: string;
}

export interface TemplateParam {
    key: string;
    label: string;
    placeholder: string;
    max_length: number;
}

export interface WhatsappTemplate {
    name: string;
    category: string;
    language: string;
    label: string;
    description: string;
    body_preview: string;
    params: TemplateParam[];
}

export function formatTs(ts: number | null): string {
    if (!ts) return '—';
    return new Intl.DateTimeFormat('pt-BR', {
        dateStyle: 'short',
        timeStyle: 'short',
        timeZone: 'America/Sao_Paulo',
    }).format(new Date(ts * 1000));
}

/** Validation messages not shown beside a field (e.g. a 422 from the service layer). */
export function FormErrors({ errors, shown }: { errors: Record<string, string | undefined>; shown: string[] }) {
    const rest = Object.entries(errors).filter(([key, message]) => message && !shown.includes(key));
    if (rest.length === 0) return null;
    return (
        <div role="alert" className="space-y-1 text-sm font-medium text-danger">
            {rest.map(([key, message]) => (
                <p key={key}>{message}</p>
            ))}
        </div>
    );
}
