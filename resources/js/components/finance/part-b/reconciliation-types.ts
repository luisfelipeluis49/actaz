export type Account = { id: number; name: string; active: boolean };
export type Category = { id: number; name: string; active: boolean; nature: string };
export type Suggestion = {
    entry_id: number;
    occurred_on: string;
    amount_cents: string;
    direction: string;
    description: string;
    date_distance: number;
    case_reference: string | null;
};
export type StatementLine = {
    id: number;
    posted_on: string;
    amount_cents: string;
    memo: string;
    status: string;
    ignored_reason: string | null;
    suggestions: Suggestion[];
    matched_entry_id: number | null;
    matched_entry_description: string | null;
    matched_entry_case_reference: string | null;
};
export type ReconciliationSummary = {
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
export type PageKind = 'pending_page' | 'reconciled_page' | 'ignored_page';

/** `yyyy-MM-dd` → `dd/MM/yyyy`. */
export const brDate = (value: string) => value.split('-').reverse().join('/');
