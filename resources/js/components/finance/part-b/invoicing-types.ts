import { formatFinanceCents } from '../../../i18n/finance-money';
import { invoicingText as text } from '../../../i18n/invoicing';
import type { MissingFee } from '../../law/cases/fees/billing-plan';

export type QueueItem = {
    time_entry_id: number;
    client_id: number;
    client_name: string;
    case_label: string;
    minutes: number;
    band_code: string;
    amount_cents: string;
    /** The case has a monthly or fixed fee, which may already pay for this work. */
    covered_by_fee?: boolean;
};
/** One month or one instalment of an agreed fee. */
export type FeeQueueItem = {
    /** What the server knows it by. */
    fee: string;
    client_id: number;
    client_name: string;
    case_label: string;
    description: string;
    due_on: string | null;
    amount_cents: string;
    /** Why a person must look before billing it; the client never reads this. */
    notes: string[];
};
export type ExpenseQueueItem = {
    expense_id: number;
    client_id: number;
    client_name: string;
    case_label: string;
    incurred_on: string;
    amount_cents: string;
};
/** Approved work that cannot be billed yet, and the first thing it is missing. */
export type BlockedItem = {
    kind: 'tempo' | 'despesa' | 'honorario';
    id: number;
    legal_case_id: number;
    case_label: string;
    client_id: number | null;
    client_name: string | null;
    missing: 'sem_contato' | 'contato_lead' | 'sem_comprovante' | 'reembolso_desfeito' | MissingFee;
    done_on: string;
    minutes: number | null;
    amount_cents: string;
};
export type RestrictedBlocked = { count: number; amount_cents: string };
export type Invoice = {
    id: number;
    client_contact_id: number;
    client_name: string;
    client_is_company?: boolean;
    client_is_simples_nacional?: boolean | null;
    status: string;
    invoice_number: string | null;
    issued_on: string | null;
    due_on: string | null;
    competence_month: string;
    gross_cents: string;
    expense_cents: string;
    /** `null` when a typed amount replaces it. */
    irrf_cents: string | null;
    /** `null` when it was not calculated. */
    csll_cents: string | null;
    csrf_cents: string;
    iss_cents: string;
    /** Federal taxes withheld by the client, typed by a person; `null` when nobody typed them. */
    typed_withheld_cents?: string | null;
    net_cents: string;
    nsfe_number: string | null;
    nsfe_issued_on: string | null;
    has_nsfe_xml: boolean;
    has_free_text: boolean;
    /** What was paid of an issued invoice; `null` for a draft and a cancelled one. */
    payment_state?: PaymentState | null;
    /** What is still to be received. */
    outstanding_cents?: string;
};
export type PaymentState = 'aberta' | 'parcial' | 'vencida' | 'paga';
/** Which part of the list is on screen. */
export type InvoicePages = { page: number; per_page: number; total: number };
export type DraftItem = {
    id: number;
    invoice_id: number;
    kind: string;
    description: string;
    quantity_minutes: number | null;
    amount_cents: string;
    /** Day of an activity; `null` when its case is hidden from this person. */
    worked_on?: string | null;
    /** What the member wrote for the firm. The client never gets it. */
    work_note?: string | null;
    /** A person wrote its text for the client. */
    has_own_text?: boolean;
};
/** What a typed federal withholding stood for when a person typed it. */
export type TypedKind = 'contribuicoes' | 'orgao_publico' | 'recibo';
/** What it would stand for now, which picks the text of its field. */
export type TypedField = TypedKind | 'nao_se_aplica';
export type WithholdingPreview = {
    gross_cents: string;
    /** `null` when a typed amount replaces it. */
    irrf_cents: string | null;
    /** `null` when it is not calculated. */
    csll_cents: string | null;
    iss_cents: string | null;
    net_cents: string | null;
    /** What must be answered before the draft can be issued. */
    missing_answer: string | null;
    /** First day from which PIS, COFINS and CSLL are calculated, while it is still to come. */
    contributions_from: string | null;
    /** True when the payer has rates of its own: a public body or a company of the Union. */
    public_body_payer?: boolean;
    /** The rule of such a payer and what it leaves open. Empty when ActaZ did not calculate by it. */
    withholding_notes?: string[];
    /** Whether who pays changes the withholding of this draft. */
    asks_payer?: boolean;
    payer?: PayerAnswers;
    /** `null` when there is nothing to type on this draft. */
    typed_field?: TypedField | null;
    typed_withheld_cents?: string | null;
};
/** What is stored about who pays, for the CNPJ of the client. */
export type PayerAnswers = {
    has_cnpj?: boolean;
    /** Sent back with an answer, so that the server can refuse one that was given for older data. */
    revision?: string | null;
    /** `0` not a public-law body, `1` Union, `2` state, `3` Federal District, `4` city. */
    public_body_level: string | null;
    federal_state_company?: boolean | null;
    csll_agreement?: boolean | null;
};
/** The one ISS rate of the firm, for the invoice and the note. */
export type IssSettings = { iss_rate_bps: number | null; iss_withheld: boolean; iss_fixo: boolean };
export type InvoicingCategory = { id: number; code: string; name: string; nature: string; active: boolean };
export type RestrictedRow = {
    client_id: number;
    client_name: string;
    case_label: string;
    count: number;
    amount_cents: string;
};
export type RestrictedExpenseRow = { client_id: number; client_name: string; count: number; amount_cents: string };
export type InvoicingFilters = {
    status: string | null;
    client_id: number | null;
    /** Part of the client's name or of the invoice number. */
    q?: string | null;
    month: string | null;
};

export type ProviderRoute =
    | { kind: 'resolved'; provider: 'sefin_nacional' | 'sao_paulo'; reason: string }
    | { kind: 'unsupported'; reason: string };

export type NfseFixedIssForm = 'zero' | 'five';

export type FirmNfseSettings = {
    firm_id: number;
    enabled: boolean;
    environment: 'homologacao' | 'producao';
    production_confirmed_at: string | null;
    cnpj: string | null;
    municipal_registration: string | null;
    municipality_ibge: string | null;
    municipality_convenio: 'desconhecido' | 'emissor_nacional' | 'emissor_proprio';
    formerly_simples_migrated: boolean;
    op_simp_nac: string | null;
    reg_ap_trib_sn: string | null;
    reg_esp_trib: string;
    national_service_code: string | null;
    municipal_service_code: string | null;
    nbs_code: string | null;
    ibscbs_c_ind_op: string | null;
    ibscbs_cst: string | null;
    ibscbs_c_class_trib: string | null;
    iss_rate_bps: number | null;
    rps_taxation: string | null;
    reg_ap_ibscbs_sn: string | null;
    ibscbs_reduction_confirmed_at: string | null;
    approx_federal_bps: number | null;
    approx_state_bps: number | null;
    approx_city_bps: number | null;
    approx_source: string | null;
    approx_source_date: string | null;
    /** How the city accepted the rate of a firm with a fixed ISS, learned from a test. */
    fixed_iss_form: NfseFixedIssForm | null;
    fixed_iss_form_accepted_on: string | null;
    fixed_iss_zero_refused_on: string | null;
    dps_series: string | null;
    next_dps_number: number;
    revision: number;
};

export type FirmCertificateSummary = {
    id: number;
    label: string;
    subject_cn: string;
    cnpj: string;
    issuer_cn: string | null;
    serial_number: string;
    not_before: string;
    expires_at: string;
    status: string;
};

export type NfseDocumentSummary = {
    id: number;
    invoice_id: number;
    provider: string;
    environment: string;
    status: string;
    dps_id: string;
    access_key: string | null;
    nfse_number: string | null;
    issued_at: string | null;
    rejection_code: string | null;
    rejection_message: string | null;
    rejection_guidance: string | null;
    cancelled_at: string | null;
    cancellation_reason_code: string | null;
    has_authorized_xml: boolean;
    invoice_out_of_sync: boolean;
    is_stale: boolean;
    /** No request of this document ever left ActaZ. */
    nothing_sent: boolean;
    /** A lookup made long enough after the last request found nothing. */
    not_found_confirmed: boolean;
    /** Cancelled because another note, which is valid, took its place. */
    replaced: boolean;
    /** The note came after the attempt was closed; no other one is issued for this invoice. */
    reopened_late: boolean;
    /** Total of the authorized note in cents, only when it is not the fee of the invoice. */
    differing_total_cents: string | null;
    /** ISS of the authorized note in cents, only when it is not the one ActaZ calculated. */
    differing_iss_cents: string | null;
    announced_iss_cents: string | null;
};

export type NfseClientAddress = {
    street: string;
    number: string;
    complement: string;
    district: string;
    city_ibge: string;
    state: string;
    postal_code: string;
};

export type NfseClientDetails = PayerAnswers & {
    address: NfseClientAddress | null;
    personal_use: boolean | null;
};

/** What the issuer needs to know about the client for this note. */
export type NfseClientQuestions = {
    address: boolean;
    personal_use: boolean;
    public_body: boolean;
    /** How payment and service relate; asked for each note. */
    purchase: boolean;
};

/** The agreed fee as the note states it, in cents. */
export type NfseFeeSplit = {
    service_cents: string;
    cbs_cents: string;
    ibs_cents: string;
    total_cents: string;
    /** What no service value can reach; `0` for most fees. */
    shortfall_cents: string;
    /** The note has the whole fee as its total, and the authority calculates the parts itself. */
    divided_by_authority: boolean;
};

/** What a person answers for this one note. The server never proposes an answer. */
export type NfseNoteAnswers = { service_date: string | null; fixed_iss_form: NfseFixedIssForm | null };

export type NfseNoteQuestions = {
    /** The days a person may type; required after the month of the invoice. */
    service_date: { first: string; last: string; required: boolean } | null;
    /** Present after the city refused a zero rate in a test. */
    fixed_iss: { zero_refused_on: string } | null;
    /** The note would come after the legal term. */
    late_notice: string | null;
};

export type NfsePreview = {
    invoice_id: number;
    invoice_number: string;
    competence_month: string;
    environment: string;
    settings_revision: number;
    is_same_id_resend: boolean;
    provider_code: string | null;
    provider_label: string | null;
    test_mode_capability: 'sandbox' | 'validate_only' | null;
    route: ProviderRoute;
    issuer_name: string;
    issuer_cnpj: string | null;
    issuer_im: string | null;
    municipality_ibge: string | null;
    tax_regime_label: string;
    iss_fixo: boolean;
    national_service_code: string | null;
    municipal_service_code: string | null;
    nbs_code: string | null;
    service_description: string;
    taker_name: string;
    taker_document_kind: string | null;
    taker_document_masked: string | null;
    taker_digest: string;
    service_gross_cents: string;
    expense_excluded_cents: string;
    iss_cents: string;
    irrf_cents: string;
    /** False when a typed amount replaces the IRRF, so its zero means nothing. */
    irrf_calculated?: boolean;
    csll_cents: string;
    csrf_cents: string;
    net_cents: string;
    /** False when nothing says how much CSLL the client withholds. */
    contributions_calculated: boolean;
    /** Typed by a person. The server refuses the note. */
    typed_withheld_cents?: string | null;
    /** Missing while an answer that decides the taxes is missing. */
    fee_split: NfseFeeSplit | null;
    provider_lines: { label: string; value: string }[];
    /** Present only when the issuer asks something about the client. */
    client_details: NfseClientDetails | null;
    client_questions: NfseClientQuestions;
    note_questions: NfseNoteQuestions;
    /** The answers this preview was calculated for. */
    answers: NfseNoteAnswers;
    public_body_payer?: boolean;
    /** See `WithholdingPreview`. */
    withholding_notes?: string[];
    blocking_issues: string[];
    can_issue: boolean;
};

export const formatCnpj = (value: string) =>
    value.length === 14 ? value.replace(/^(.{2})(.{3})(.{3})(.{4})(.{2})$/, '$1.$2.$3/$4-$5') : value;
export const money = (value: string) => formatFinanceCents(value);
export const shortMonth = (value: string) => value.slice(0, 7);
export const hours = (minutes: number) => `${Math.floor(minutes / 60)}:${String(minutes % 60).padStart(2, '0')}`;
/** Whether the firm issues notes, and in which environment. */
export function nfseState({ enabled, environment }: Pick<FirmNfseSettings, 'enabled' | 'environment'>): string {
    if (!enabled) return 'Desativada';
    return environment === 'producao' ? 'Ativa · Produção' : 'Ativa · Homologação (sem valor fiscal)';
}

export const brDate = (value: string) => value.split('-').reverse().join('/');
const STATUS_LABELS: Record<string, string> = {
    rascunho: text.draftStatus,
    emitida: text.issuedStatus,
    cancelada: text.canceledStatus,
    aberta: text.openStatus,
    parcial: text.partlyPaidStatus,
    vencida: text.overdueStatus,
    paga: text.paidStatus,
};
/** An issued invoice says how its payment stands, not only that it was issued. */
export const stateOf = ({ status, payment_state: payment }: Invoice) => payment ?? status;
export const statusLabel = (state: string) => STATUS_LABELS[state] ?? state;

export function groupBy<T>(rows: T[], key: (row: T) => string | number): Record<string, T[]> {
    return rows.reduce<Record<string, T[]>>((groups, row) => {
        (groups[key(row)] ??= []).push(row);
        return groups;
    }, {});
}

/** Sum of `amount_cents` (i64 as string) for the rows, exact via BigInt. */
export function sumCents<T extends { amount_cents: string }>(rows: T[]): bigint {
    return rows.reduce((sum, row) => sum + BigInt(row.amount_cents), 0n);
}
