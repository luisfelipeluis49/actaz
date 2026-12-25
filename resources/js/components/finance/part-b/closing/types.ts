export type MonthRow = { month: string; closed: boolean };

export type Review = {
    month: string;
    closed: boolean;
    result: { recognition: string; income_cents: string; expense_cents: string; result_cents: string };
    /** Self-employed lawyers: who paid, signed; what is spent has the type "—". */
    payer_split: { payer_type: string; total_cents: string }[];
    estimate: { net_due_cents: string; calculated: boolean } | null;
    pending_lines: number;
    drafts: number;
    earlier_open: string[];
    digest: string;
};

export type Closing = {
    month: string;
    closed_by: string | null;
    closed_at: string;
    reopened_by: string | null;
    reopened_at: string | null;
    reopen_reason: string | null;
};
