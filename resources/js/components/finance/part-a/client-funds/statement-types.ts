import { clientFundsText as text } from '../../../../i18n/client-funds';

/** Shapes shared by the statement screen and its print version. */
export type StatementDetail = {
    id: number;
    year: number;
    number: number;
    contact_id?: number;
    client_name: string;
    gross_cents: string;
    fees_cents: string;
    expenses_cents: string;
    tax_cents: string;
    net_cents: string;
    transferred_on: string;
    proof_reference: string;
    tax_description: string | null;
    reversed: boolean;
};
export type StatementItem = {
    receipt_id: number;
    origin: string;
    cleared_on: string;
    legal_case_id?: number | null;
    case_reference: string | null;
    gross_cents: string;
    fee_cents: string;
    expense_cents: string;
    tax_cents: string;
    net_cents: string;
    authorization_kind: string | null;
    authorization_reference: string | null;
    authorization_clause: string | null;
    authorization_signed_on: string | null;
};
export type StatementExpense = {
    expense_id: number;
    amount_cents: string;
    legal_case_id?: number;
    case_reference: string | null;
    category_name: string;
    description: string;
    incurred_on: string;
    proof_reference: string | null;
};

export const statementNumber = (statement: { year: number; number: number }) =>
    `${statement.year}/${String(statement.number).padStart(4, '0')}`;

export const originLabel = (origin: string) =>
    text.originLabels[origin as keyof typeof text.originLabels] ?? origin.replaceAll('_', ' ');

/** Authorization cell text; `formatDate` lets the print version format the signed date (screen shows it raw). */
export function authorizationText(item: StatementItem, formatDate: (value: string) => string = (value) => value) {
    if (item.authorization_clause !== null && item.authorization_clause !== undefined) return item.authorization_clause;
    if (!item.authorization_reference) return '—';
    const signed = item.authorization_signed_on ? ` · ${formatDate(item.authorization_signed_on)}` : '';
    return `${item.authorization_reference}${signed}`;
}
