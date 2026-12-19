import { formatFinanceCents } from '../../../i18n/finance-money';
import { invoicingText as text } from '../../../i18n/invoicing';

export type QueueItem = {
    time_entry_id: number;
    client_id: number;
    client_name: string;
    case_label: string;
    minutes: number;
    band_code: string;
    amount_cents: string;
};
export type ExpenseQueueItem = {
    expense_id: number;
    client_id: number;
    client_name: string;
    case_label: string;
    incurred_on: string;
    amount_cents: string;
};
export type Invoice = {
    id: number;
    client_contact_id: number;
    client_name: string;
    status: string;
    invoice_number: string | null;
    issued_on: string | null;
    due_on: string | null;
    competence_month: string;
    gross_cents: string;
    expense_cents: string;
    irrf_cents: string;
    csrf_cents: string;
    iss_cents: string;
    net_cents: string;
    nsfe_number: string | null;
    nsfe_issued_on: string | null;
    has_nsfe_xml: boolean;
    has_free_text: boolean;
};
export type DraftItem = {
    id: number;
    invoice_id: number;
    kind: string;
    description: string;
    quantity_minutes: number | null;
    amount_cents: string;
};
export type WithholdingPreview = {
    gross_cents: string;
    irrf_cents: string;
    csrf_cents: string;
    iss_cents: string;
    net_cents: string;
};
export type InvoicingCategory = { id: number; code: string; name: string; nature: string; active: boolean };
export type RestrictedRow = {
    client_id: number;
    client_name: string;
    case_label: string;
    count: number;
    amount_cents: string;
};
export type RestrictedExpenseRow = { client_id: number; client_name: string; count: number; amount_cents: string };
export type InvoicingFilters = { status: string | null; client_id: number | null; month: string | null };

export const money = (value: string) => formatFinanceCents(value);
export const shortMonth = (value: string) => value.slice(0, 7);
export const hours = (minutes: number) => `${Math.floor(minutes / 60)}:${String(minutes % 60).padStart(2, '0')}`;
export const brDate = (value: string) => value.split('-').reverse().join('/');
export const statusLabel = (status: string) =>
    status === 'rascunho' ? text.draftStatus : status === 'emitida' ? text.issuedStatus : text.canceledStatus;

export function groupBy<T>(rows: T[], key: (row: T) => string | number): Record<string, T[]> {
    return rows.reduce<Record<string, T[]>>((groups, row) => {
        (groups[key(row)] ??= []).push(row);
        return groups;
    }, {});
}

/** Sum of `amount_cents` (i64 as string) for the rows, exact via BigInt. */
export function sumCents<T extends { amount_cents: string }>(rows: T[]): bigint {
    return rows.reduce((sum, row) => sum + BigInt(row.amount_cents), 0n);
}
