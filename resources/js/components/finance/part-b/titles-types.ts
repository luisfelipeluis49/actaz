import { formatFinanceCents } from '../../../i18n/finance-money';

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
    paid_on: string;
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
};
export type TitleTotals = { open_cents: string; overdue_cents: string; paid_period_cents: string };

export const money = formatFinanceCents;
export const datePtBr = (value: string) => {
    const [year, month, day] = value.split('-');
    return `${day}/${month}/${year}`;
};
/** i64 cents (string) → `1234,56` for a BRL text input, exact via BigInt. */
export const centsInput = (value: string) => {
    const cents = BigInt(value);
    const sign = cents < 0n ? '-' : '';
    const absolute = cents < 0n ? -cents : cents;
    return `${sign}${absolute / 100n},${(absolute % 100n).toString().padStart(2, '0')}`;
};
/** `1.234,56` → `"123456"` cents, or null when the text is not a BRL amount. */
export const parseBrlCents = (value: string): string | null => {
    const clean = value.replaceAll('.', '').trim();
    if (!/^\d+(,\d{0,2})?$/.test(clean)) return null;
    const [reais, centavos = ''] = clean.split(',');
    return (BigInt(reais) * 100n + BigInt(centavos.padEnd(2, '0') || '0')).toString();
};
export const isOpen = (title: FinanceTitle) => title.status === 'aberto' || title.status === 'parcial';
