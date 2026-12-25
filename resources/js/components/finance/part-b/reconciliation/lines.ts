import { bookedLater, monthName, shortDate } from '../dates';
import type { LedgerCategory } from '../ledger-types';

/** An entry of the books with the same amount, up to three days away; for a line of a closed month also a later one. */
export type Suggestion = {
    entry_id: number;
    occurred_on: string;
    /** The day the client paid, when the payment was booked later because that month was closed. */
    paid_on?: string | null;
    amount_cents: string;
    direction: string;
    description: string;
    date_distance: number;
    case_reference: string | null;
};
/** A line of the bank's statement; money that left the account is negative. */
export type StatementLine = {
    id: number;
    posted_on: string;
    amount_cents: string;
    memo: string;
    status: string;
    ignored_reason: string | null;
    /** The closest one first. */
    suggestions: Suggestion[];
    matched_entry_id: number | null;
    matched_entry_description: string | null;
    matched_entry_case_reference: string | null;
};
export type Summary = {
    ledger_balance_cents: string;
    statement_ledger_balance_cents: string | null;
    statement_balance_cents: string | null;
    statement_balance_date: string | null;
    difference_cents: string | null;
    pending_count: number;
    reconciled_count: number;
    ignored_count: number;
    unmatched_entry_count: number;
};
export type Pagination = { page: number; last_page: number };
export type Account = { id: number; name: string; kind: string; active: boolean };
export type Months = { from: string; until: string };
/** What the server sends to the page. */
export type ReconciliationPage = {
    firm: { name: string };
    accounts: Account[];
    categories: LedgerCategory[];
    selected_account_id: number | null;
    filters: Months;
    pending_lines: StatementLine[];
    reconciled_lines: StatementLine[];
    ignored_lines: StatementLine[];
    pending_pagination: Pagination;
    reconciled_pagination: Pagination;
    ignored_pagination: Pagination;
    summary: Summary | null;
    can_manage: boolean;
};
export type LineGroup = 'pending' | 'reconciled' | 'ignored';

export const RECONCILIATION_URL = '/erp/financeiro/conciliacao';

export const totalOf = ({ pending_count: pending, reconciled_count: reconciled, ignored_count: ignored }: Summary) =>
    pending + reconciled + ignored;

export const lineCount = (count: number) => (count === 1 ? '1 linha' : `${count} linhas`);

/** "dezembro", "outubro a dezembro" or "novembro de 2025 a janeiro de 2026". */
export function periodText({ from, until }: Months, now: string): string {
    return from === until ? monthName(from, now) : `${monthName(from, until)} a ${monthName(until, now)}`;
}

/** "Mesma data" or "1 dia antes, em 03/12": how far the entry is from the line. */
export function distanceText(suggestion: Suggestion, line: StatementLine): string {
    const { occurred_on: entry, paid_on: paid, date_distance: days } = suggestion;
    if (paid) return bookedLater(paid, entry);
    if (days === 0) return 'Mesma data';
    const side = entry < line.posted_on ? 'antes' : 'depois';
    return `${days === 1 ? '1 dia' : `${days} dias`} ${side}, em ${shortDate(entry, line.posted_on)}`;
}

/** What the bank wrote, or how to call a line without words. */
export const nameOf = ({ memo, posted_on: date }: StatementLine) => memo || `Linha de ${shortDate(date)}`;
