import { clientFundsText as text } from '../../../../i18n/client-funds';
import type { FeeChoice } from './StatementFee';

export type Receipt = {
    id: number;
    contact_id: number;
    client_name: string;
    legal_case_id: number | null;
    case_reference: string | null;
    origin: string;
    gross_cents: string;
    balance_cents: string;
    cleared_on: string;
    description: string;
    warning_on: string;
    critical_on: string;
    deadline_status: string;
};
export type Balance = { contact_id: number; client_name: string; balance_cents: string; receipt_count: number };
export type FundStatement = {
    id: number;
    year: number;
    number: number;
    contact_id: number;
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
export type Authorization = {
    id: number;
    contact_id: number;
    client_name: string;
    legal_case_id: number | null;
    kind: string;
    document_reference: string;
    clause: string | null;
    signed_on: string | null;
    revoked: boolean;
};
export type RetentionAgreement = {
    id: number;
    legal_case_id: number;
    contact_id: number;
    version: number;
    fee_kind: string;
    /** Its days, `yyyy-mm-dd`; `valid_until` is the first one without it. */
    valid_from: string;
    valid_until: string | null;
    case_reference: string;
    reference: string;
};
export type Client = { id: number; name: string };
export type Case = { id: number; contact_id: number | null; reference: string };
export type Account = { id: number; name: string; kind: string; active: boolean };
export type FundExpense = { id: number; contact_id: number; client_name: string; amount_cents: string };
export type FeeTitle = {
    id: number;
    contact_id: number;
    legal_case_id: number | null;
    /** The title of an invoice names no case: these are the cases that the invoice has. */
    case_ids: number[];
    outstanding_cents: string;
};
export type ClientFundsProps = {
    firm: { name: string };
    receipts: Receipt[];
    balances: Balance[];
    statements: FundStatement[];
    authorizations: Authorization[];
    retention_agreements: RetentionAgreement[];
    fee_titles: FeeTitle[];
    /** What a fee kept without a title can stand for. */
    fee_choices: FeeChoice[];
    clients: Client[];
    cases: Case[];
    accounts: Account[];
    expenses: FundExpense[];
    /** Null: there are some, but no key opens them. */
    bank_details: [number, string | null][];
    can_manage: boolean;
};

export const path = '/erp/financeiro/valores-de-terceiros';

export const accountKindLabel = (kind: string) => text.accountKindLabels[kind as keyof typeof text.accountKindLabels];
export const authorizationKindLabel = (kind: string) =>
    text.authorizationTypeLabels[kind as keyof typeof text.authorizationTypeLabels];
