export type TitleAccount = { id: number; name: string; active: boolean };
export type TitleCategory = { id: number; name: string; nature: string; active: boolean };
export type FinanceTitle = {
    id: number;
    kind: 'pagar' | 'receber';
    category_id: number;
    category_name: string;
    default_account_id: number | null;
    description: string;
    document_number: string | null;
    issued_on: string;
    due_on: string;
    competence_month: string;
    amount_cents: string;
    paid_cents: string;
    outstanding_cents: string;
    status: string;
    overdue: boolean;
    installment_index: number | null;
    installment_total: number | null;
    contact_name: string | null;
    contact_email_available: boolean;
    contact_phone_available: boolean;
    case_reference: string | null;
    contributions_not_calculated?: boolean;
    /** The amount is already less the federal withholding that a person typed on the invoice. */
    withholding_typed?: boolean;
};
export type ChargeConfig = {
    title_id: number;
    multa_bps: number;
    encargos_mode: string;
    contratual_monthly_bps: number | null;
};
export type Reminder = {
    id: number;
    title_id: number;
    offset_days: number;
    channel: string;
    timezone: string;
    scheduled_at: string;
    status: string;
    active: boolean;
    delivery_status: 'agendado' | 'enviado' | 'nao_enviado' | 'nao_confirmado';
    failure_reason: string | null;
    sent_at: string | null;
};
export type ChargePreview = {
    title_id: number;
    principal_cents: string;
    correction_cents: string;
    interest_cents: string;
    multa_cents: string;
    extra_cents: string;
    error: string | null;
};
export type Settlement = {
    id: number;
    title_id: number;
    entry_id: number;
    principal_cents: string;
    acrescimo_cents: string;
    desconto_cents: string;
    /** The day it is booked. */
    paid_on: string;
    /** The day the client paid, when that month was closed. */
    provider_paid_on?: string | null;
    reversed: boolean;
};
export type TitleKind = 'pagar' | 'receber';
export type TitleFilters = {
    status: string | null;
    overdue: boolean | null;
    due_from: string | null;
    due_until: string | null;
    category_id: number | null;
    contact_id: number | null;
    legal_case_id: number | null;
    forecast: boolean | null;
};
export type TitleTotals = { open_cents: string; overdue_cents: string; paid_period_cents: string };
/** Titles that this person created and somebody else has to settle or cancel. */
export type OwnTitles = {
    title_ids: number[];
    /** Those of them that nobody else in the firm may settle or cancel either. */
    alone_ids: number[];
};
/** An open title that an invoice or a fee event made: only that cancels it. */
export type LinkedTitle = {
    title_id: number;
    source: 'fatura' | 'honorario';
    /** Where to cancel it; empty when this person may not open the case. */
    href: string | null;
};
/** What the server sends to the page of titles. */
export type TitlesPage = {
    firm: { name: string };
    kind: TitleKind;
    filters: TitleFilters;
    /** The name of the case filtered by, when the person may open it. */
    case_label: string | null;
    accounts: TitleAccount[];
    categories: TitleCategory[];
    titles: FinanceTitle[];
    settlements: Settlement[];
    own_titles: OwnTitles;
    linked_titles: LinkedTitle[];
    charge_settings: ChargeConfig[];
    reminders: Reminder[];
    collection_reminders_auto_send: boolean;
    charge_previews: ChargePreview[];
    /** Today in Brasília. */
    preview_date: string;
    collection_note: string;
    totals: TitleTotals;
};

export const isOpen = (title: FinanceTitle) => title.status === 'aberto' || title.status === 'parcial';
