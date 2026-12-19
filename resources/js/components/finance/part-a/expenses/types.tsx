export type Account = { id: number; name: string; active: boolean };
export type Category = { id: number; name: string; nature: string; active: boolean };
export type Receipt = { id: number; original_name: string; sha256: string; size_bytes: number; mime_type: string };
export type Expense = {
    id: number;
    legal_case_id: number | null;
    case_reference: string;
    contact_id: number | null;
    contact_name: string | null;
    incurred_on: string;
    amount_cents: string;
    opponent_reimbursed_cents: string;
    category_id: number;
    category_name: string;
    description: string;
    supplier: string | null;
    reimbursable: boolean;
    funding_state: string;
    status: string;
    paid_on: string | null;
    receipt_count: number;
    reimbursement_title_id: number | null;
    receipts: Receipt[];
};

export const funding: Record<string, string> = {
    paga_pelo_cliente: 'Paga pelo cliente',
    adiantada_escritorio_pendente: 'Adiantada pelo escritório · pendente',
    adiantada_escritorio_ja_reembolsada: 'Adiantada pelo escritório · reembolsada',
};
export const statusLabel: Record<string, string> = {
    registrada: 'Registrada',
    em_reembolso: 'Em reembolso',
    reembolsada: 'Reembolsada',
    cancelada: 'Cancelada',
};

/** Amount in cents shown as "1234,56" (edit placeholder / default), kept from the original screen. */
export const centsAsInput = (cents: string) => (Number(cents) / 100).toFixed(2).replace('.', ',');

export function ErrorMessages({ errors }: { errors: Record<string, string> }) {
    const messages = Object.values(errors).filter(Boolean);
    if (messages.length === 0) return null;
    return (
        <ul role="alert" aria-live="assertive" className="grid gap-1 text-sm font-medium text-danger">
            {messages.map((message, index) => (
                <li key={`${message}-${index}`}>{message}</li>
            ))}
        </ul>
    );
}

export function pageHref(page: number) {
    const params = new URLSearchParams(window.location.search);
    params.set('page', String(page));
    return `${window.location.pathname}?${params.toString()}`;
}
