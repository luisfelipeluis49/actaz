/** Cents as text. The unbilled figures are null for who does not manage the firm's finances. */
export type Amounts = {
    minutes: number | null;
    time_cents: string | null;
    expense_cents: string | null;
    invoiced_cents: string;
    received_cents: string;
    open_cents: string;
};
export type Terms = {
    kind: 'contratual_fixo' | 'contratual_mensal' | 'exito' | 'hora';
    amount_cents: string | null;
    success_bps: number | null;
    minimum_cents: string | null;
};
export type Line = {
    case_id: number;
    title: string;
    case_number: string | null;
    client_id: number | null;
    client_name: string | null;
    /** Every fee in force; they add up. None when nobody registered one. */
    terms: Terms[];
    figures: Amounts;
};
export type Listing = {
    rows: Line[];
    restricted: { count: number; figures: Amounts } | null;
    unassigned: Amounts | null;
    totals: Amounts;
    fixed_fees_cents: string;
    case_count: number;
    page: number;
    last_page: number;
    clients: { id: number; name: string }[];
};
export type BillingFilters = { client_id: number | null; pending: string | null; q: string };
export type BillingPage = {
    firm: { name: string };
    listing: Listing;
    filters: BillingFilters;
    can_manage: boolean;
    can_log_expenses: boolean;
};
