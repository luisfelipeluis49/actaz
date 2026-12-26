import type { BadgeTone } from '../../../ui';

export type Account = { id: number; name: string; kind: string; active: boolean };
export type Category = { id: number; code: string; name: string; nature: string; active: boolean };
export type Receipt = { id: number; original_name: string; sha256: string; size_bytes: number; mime_type: string };
export type Expense = {
    id: number;
    legal_case_id: number | null;
    case_reference: string;
    contact_id: number | null;
    contact_name: string | null;
    incurred_on: string;
    amount_cents: string;
    /** The firm's part of what the opposing party paid back. */
    opponent_reimbursed_cents: string;
    category_id: number;
    category_name: string;
    description: string;
    supplier: string | null;
    /** There is a text, but no key opens it. */
    description_unreadable: boolean;
    supplier_unreadable: boolean;
    reimbursable: boolean;
    funding_state: string;
    status: string;
    paid_on: string | null;
    receipt_count: number;
    reimbursement_title_id: number | null;
    receipts: Receipt[];
};
/** What the server sends to the page of expenses, of the firm or of one case. */
export type ExpensesPage = {
    firm: { name: string };
    expenses: Expense[];
    page: number;
    per_page: number;
    total: number;
    total_cents: string;
    /** Only for those who manage the finances. */
    accounts: Account[];
    categories: Category[];
    case_id: number | null;
    contact_id: number | null;
    can_manage: boolean;
    can_log: boolean;
    is_case_context: boolean;
};

export const EXPENSES_URL = '/erp/financeiro/despesas';

export const PAID_BY_CLIENT = 'paga_pelo_cliente';
export const ADVANCED = 'adiantada_escritorio_pendente';
const ALREADY_REPAID = 'adiantada_escritorio_ja_reembolsada';

export const PAYERS = [
    { value: ADVANCED, label: 'Escritório' },
    { value: ALREADY_REPAID, label: 'Escritório, já reembolsado' },
    { value: PAID_BY_CLIENT, label: 'Cliente' },
];
export const STATUSES = [
    { value: 'registrada', label: 'Registrada' },
    { value: 'em_reembolso', label: 'Em reembolso' },
    { value: 'reembolsada', label: 'Reembolsada' },
    { value: 'cancelada', label: 'Cancelada' },
];

export const isPaidByClient = (expense: Expense) => expense.funding_state === PAID_BY_CLIENT;
/** Only what is still registered can change, receive a receipt or be cancelled. */
export const isEditable = (expense: Expense) => expense.status === 'registrada';

/** The firm's advance less what the opposing party already paid back. */
export const outstandingCents = (expense: Expense) =>
    (BigInt(expense.amount_cents) - BigInt(expense.opponent_reimbursed_cents)).toString();

/** Paid by the firm, owed by a known client and not charged yet. */
export const isChargeable = (expense: Expense) =>
    expense.contact_id !== null &&
    isEditable(expense) &&
    expense.funding_state === ADVANCED &&
    expense.reimbursable &&
    expense.reimbursement_title_id === null;

/** Where the money of an expense stands. */
export function stateOf(expense: Expense): { label: string; tone: BadgeTone } {
    const { status, funding_state: funding, reimbursable } = expense;
    if (status === 'cancelada') return { label: 'Cancelada', tone: 'neutral' };
    if (status === 'em_reembolso') return { label: 'Em reembolso', tone: 'info' };
    if (status === 'reembolsada' || funding === ALREADY_REPAID) return { label: 'Reembolsada', tone: 'success' };
    if (funding === PAID_BY_CLIENT) return { label: 'Paga pelo cliente', tone: 'neutral' };
    return reimbursable ? { label: 'A cobrar', tone: 'warning' } : { label: 'Custo do escritório', tone: 'neutral' };
}
