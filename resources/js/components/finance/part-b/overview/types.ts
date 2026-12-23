import type { FlowFilters, FlowRow } from '../cash-flow/flow';

export type Balance = {
    open_cents: string;
    open_count: number;
    overdue_cents: string;
    overdue_count: number;
    soon_cents: string;
    soon_count: number;
    /** Open titles due before the forecast's period. */
    older_count: number;
};
export type PendingAccount = {
    account_id: number;
    account_name: string;
    pending_count: number;
    first_month: string;
    last_month: string;
};
export type OverviewPage = {
    firm: { name: string };
    today: string;
    /** The last day "due soon" covers. */
    soon: string;
    receivable: Balance;
    payable: Balance;
    cash: { today_cents: string; forecast_cents: string; until: string };
    flow: { rows: FlowRow[]; filters: FlowFilters };
    pending_lines: PendingAccount[];
    month: {
        month: string;
        recognition: string;
        income_cents: string;
        expense_cents: string;
        result_cents: string;
    };
    /** Overdue receivables by age, keyed as the delinquency page names the ranges. */
    aging: Record<string, string>;
};
