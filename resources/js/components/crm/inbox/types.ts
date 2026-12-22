import type { contactSources } from '../../../i18n/crm';

export type Channel = keyof typeof contactSources;

export interface InboxEntry {
    id: number;
    contact_id: number;
    contact_name: string;
    contact_type: string;
    interaction_id: number | null;
    channel: Channel;
    entry_point: string | null;
    whatsapp_thread_id: number | null;
    portal_requirement_id: number | null;
    portal_case_id: number | null;
    status: 'pending' | 'handled';
    assigned_user_id: number | null;
    assigned_user_name: string | null;
    assigned_at: number | null;
    handled_by_user_id: number | null;
    handled_by_user_name: string | null;
    handled_at: number | null;
    potential_duplicate: boolean;
    duplicate_candidate_ids: number[];
    needs_human_reply: boolean;
    matched_by: string | null;
    revision: number;
    captured_at: number;
}

export interface MemberOption {
    user_id: number;
    name: string;
}

export interface InboxFilterValues {
    canal: string | null;
    status: string | null;
    atribuido: string | null;
    duplicado: boolean;
    resposta: boolean;
}

export const INBOX_PATH = '/erp/crm/captura';

/** The server sends at most this many entries, newest first. */
export const INBOX_LIMIT = 100;

/** Without a status in the address the inbox shows what still needs someone. */
export const statusOf = ({ status }: InboxFilterValues): InboxEntry['status'] =>
    status === 'handled' ? 'handled' : 'pending';
