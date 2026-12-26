import { money, sumCents } from '../money';
import type { Amounts, Terms } from './types';
import { caseBillingText as text } from '../../../../i18n/caseBilling';

export const BILLING_URL = '/erp/juridico/faturamento';
export const INVOICING_URL = '/erp/financeiro/faturamento';
export const EXPENSES_URL = '/erp/financeiro/despesas';
export const TITLES_URL = '/erp/financeiro/titulos';

export const toBillCents = ({ time_cents: time, expense_cents: expenses }: Amounts) =>
    sumCents([time ?? '0', expenses ?? '0']);

/** "12:30": the approved minutes waiting for an invoice. */
export const hoursOf = (minutes: number) => `${Math.floor(minutes / 60)}:${String(minutes % 60).padStart(2, '0')}`;

export const receivablesHref = (client: number | null) =>
    client === null ? `${TITLES_URL}?kind=receber` : `${TITLES_URL}?kind=receber&contact_id=${client}`;

/** The titles that are wholly or partly the case's: its sucumbência, its invoices and its reimbursements. */
export const caseTitlesHref = (caseId: number) => `${TITLES_URL}?kind=receber&legal_case_id=${caseId}`;

/** The expenses of the case when the person may open them by case; otherwise the client's pending ones. */
export function expensesHref(caseId: number, client: number | null, canLog: boolean): string {
    if (canLog) return `${EXPENSES_URL}?case_id=${caseId}`;
    const query = new URLSearchParams({ status: 'registrada', funding_state: 'adiantada_escritorio_pendente' });
    if (client !== null) query.set('contact_id', String(client));
    return `${EXPENSES_URL}?${query}`;
}

/** The agreed terms in words: an amount when there is one, otherwise how the fee is worked out. */
function termsText({ kind, amount_cents: amount, success_bps: bps, minimum_cents: minimum }: Terms) {
    if (kind === 'hora') return { main: text.hourly, note: null };
    if (kind === 'exito') {
        const percent = `${((bps ?? 0) / 100).toLocaleString('pt-BR')}%`;
        return { main: text.success(percent), note: minimum ? text.minimum(money(minimum)) : null };
    }
    const value = money(amount ?? '0');
    return { main: kind === 'contratual_mensal' ? text.monthly(value) : value, note: null };
}

/** Every fee in force. One is shown as it is; several are counted, with each one below. */
export function feesText(fees: Terms[]) {
    const texts = fees.map(termsText);
    if (texts.length === 1) {
        const [{ main, note }] = texts;
        return { main, notes: note ? [note] : [], spoken: main };
    }
    const notes = texts.map(({ main, note }) => (note ? `${main}, ${note}` : main));
    const main = text.severalFees(fees.length);
    return { main, notes, spoken: `${main} (${notes.join('; ')})` };
}
