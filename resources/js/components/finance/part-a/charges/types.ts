export type Account = { id: number; name: string; kind: string; active: boolean };
export type Connection = {
    id: number;
    public_id: string;
    provider: string;
    environment: string;
    status: string;
    account_id: number | null;
    configured_at: string;
    /** No key opens the stored secret: it counts as not configured. */
    key_unreadable?: boolean;
    token_unreadable?: boolean;
    boleto_liberado: boolean;
    boleto_confirmed_on: string | null;
    boleto_confirmation_reference: string | null;
    boleto_settings_verified_on?: string | null;
    boleto_dashboard_verified_on?: string | null;
    boleto_serasa_verified_on?: string | null;
};
export type ChargeableTitle = {
    id: number;
    due_on: string;
    outstanding_cents: string;
    status: string;
    contact_id: number | null;
    contact_name: string | null;
    contributions_not_calculated?: boolean;
};
export type Charge = {
    id: number;
    title_id: number;
    kind: 'boleto' | 'pix';
    amount_cents: string;
    due_on: string;
    status: string;
    generic_description: string;
    payment_payload: string | null;
    payment_line: string | null;
    /** The code or the link is stored, but no key opens it. */
    payment_unreadable?: boolean;
    contributions_not_calculated?: boolean;
};
export type InboxError = { id: number; kind: string; error_code: string | null; attempts: number; received_at: string };

export const datePtBr = (value: string) => {
    const [year, month, day] = value.slice(0, 10).split('-');
    return `${day}/${month}/${year}`;
};

/** A title already has a live charge in one of these states, so no new charge can be generated. */
export const OPEN_CHARGE_STATUSES = [
    'criando',
    'aguardando_dados',
    'pendente',
    'confirmado',
    'cancelamento_pendente',
    'requer_conciliacao',
    'erro',
];
/** States in which a manager can still cancel a charge. */
export const CANCELLABLE_STATUSES = ['criando', 'aguardando_dados', 'pendente', 'confirmado', 'erro'];
