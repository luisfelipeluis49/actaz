export type LedgerAccount = {
    id: number;
    kind: string;
    name: string;
    bank_code: string | null;
    branch: string | null;
    account_number_last4: string | null;
    account_number_present: boolean;
    active: boolean;
    /** Invoices tell the client to pay into it. */
    shown_on_invoices: boolean;
    opening_balance_cents: string;
    opened_on: string;
    balance_cents: string;
};
export type LedgerCategory = { id: number; code: string; name: string; nature: string; active: boolean };
export type LedgerEntry = {
    id: number;
    account_id: number;
    account_name: string;
    category_id: number;
    category_name: string;
    nature: string;
    amount_cents: string;
    direction: string;
    occurred_on: string;
    competence_month: string;
    description: string;
    case_reference: string | null;
    reverses_entry_id: number | null;
    reversal_reason: string | null;
    active_title_settlement_id: number | null;
    /** First day of the closed month that this entry corrects. */
    corrects_month?: string | null;
    transfer_group_id: string | null;
};
export type FiscalSettings = { legal_form: string; tax_regime: string; revenue_recognition: string };
/** What the server sends to the overview of the money. */
export type LedgerPage = {
    firm: { name: string };
    accounts: LedgerAccount[];
    /** By account; only for who may change them. Null: there is one, but no key opens it. */
    pix_keys: Record<number, string | null>;
    categories: LedgerCategory[];
    /** The latest ones, newest first, up to `ENTRY_LIMIT`. */
    entries: LedgerEntry[];
    fiscal: FiscalSettings;
    personal_expense_warning: boolean;
    client_fund_overdue_count: number;
    /** First days of the closed months, newest first. */
    closed_months?: string[];
};

export const LEDGER_URL = '/erp/financeiro';
export const ENTRY_LIMIT = 500;

type AnyAccount = { kind: string; active: boolean };

export const activeAccounts = <T extends AnyAccount>(accounts: T[]) => accounts.filter((account) => account.active);
/** Active accounts with the banks first: most of the money moves there, so forms start with one. */
export const usualAccounts = <T extends AnyAccount>(accounts: T[]) => {
    const active = activeAccounts(accounts);
    const isBank = ({ kind }: AnyAccount) => kind === 'banco';
    return [...active.filter(isBank), ...active.filter((account) => !isBank(account))];
};
export const optionsOf = (records: { id: number; name: string }[]) =>
    records.map(({ id, name }) => ({ value: String(id), label: name }));

/** Money that belongs to clients goes through these accounts; it is never the firm's. */
export const isThirdParty = (account: LedgerAccount) => account.kind === 'transitoria_terceiros';

const RESERVED = ['valores_terceiros', 'honorarios_sucumbencia', 'passivo_fundos_clientes'];

/** The server only posts to these categories through their own screens and refuses them in a manual entry. */
export function takesManualEntries({ active, code, nature }: LedgerCategory): boolean {
    const reserved = RESERVED.includes(code) || code.startsWith('sucumbencia_');
    return active && !reserved && nature !== 'passivo_terceiros';
}
