import { formatFinanceCents } from '../../../i18n/finance-money';

export type LedgerAccount = {
    id: number;
    kind: string;
    name: string;
    bank_code: string | null;
    branch: string | null;
    account_number_last4: string | null;
    account_number_present: boolean;
    active: boolean;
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
    transfer_group_id: string | null;
};
export type FiscalSettings = { legal_form: string; tax_regime: string; revenue_recognition: string };

export const money = formatFinanceCents;
export const today = new Date().toISOString().slice(0, 10);
export const month = today.slice(0, 7);

export function recognitionDefault(regime: string): string {
    return regime === 'lucro_real' ? 'competencia' : 'caixa';
}

export const activeAccounts = (accounts: LedgerAccount[]) => accounts.filter((account) => account.active);
export const accountOptions = (accounts: LedgerAccount[]) =>
    accounts.map((account) => ({ value: String(account.id), label: account.name }));
