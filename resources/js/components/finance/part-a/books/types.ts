export type BasisRow = { month: string; direction: string; total_cents: string };
export type Withholding = {
    month: string;
    payer: string;
    payer_id: number;
    payer_document_masked: string;
    invoice_number: string;
    /** `null` when a typed amount replaces it. */
    irrf_cents: string | null;
    /** `null` when it was not calculated. */
    csll_cents: string | null;
    /** PIS, COFINS and CSLL in one amount, only on old invoices. */
    csrf_cents: string;
    iss_cents: string;
    /** Federal taxes withheld by the client, typed by a person; `null` when nobody typed them. */
    typed_withheld_cents?: string | null;
    total_cents: string;
};
export type WithholdingTotal = {
    month: string;
    payer: string;
    payer_id: number;
    payer_document_masked: string;
    total_cents: string;
    /** Invoices whose PIS, COFINS and CSLL were neither calculated nor typed. */
    not_calculated: number;
    /** Invoices whose federal withholding was typed. */
    typed?: number;
};
export type Autonomo = { month: string; payer_type: string; direction: string; total_cents: string };
export type Book = { category_code: string; category_name: string; direction: string; total_cents: string };
export type ThirdPartySubledgerRow = {
    client_name: string;
    case_reference: string | null;
    receipt_count: number;
    balance_cents: string;
};
export type Report = {
    legal_form: string;
    recognition: string;
    cash_book: Book[];
    cash_basis: BasisRow[];
    accrual_basis: BasisRow[];
    withholding: Withholding[];
    withholding_totals: WithholdingTotal[];
    autonomo: Autonomo[];
    autonomo_year_summary: Autonomo[];
    personal_expenses_cents: string;
    third_party_subledger: ThirdPartySubledgerRow[];
};

export const monthName = (month: string) => {
    if (/^\d{4}$/.test(month)) return month;
    const date = new Date(`${month}-01T12:00:00`);
    return new Intl.DateTimeFormat('pt-BR', { month: 'long', year: 'numeric', timeZone: 'UTC' }).format(date);
};

export function autonomoDirection(row: Autonomo) {
    if (row.payer_type === '—') {
        return row.direction === 'entrada' ? 'Reversão de despesa dedutível' : 'Despesa dedutível';
    }
    return row.direction === 'entrada' ? `Recebimento ${row.payer_type}` : `Estorno de recebimento ${row.payer_type}`;
}
