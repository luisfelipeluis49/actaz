import { portalStrings } from '../../i18n/portal';
import { Badge } from '../ui';

const states = portalStrings.invoices.states;
const TONES = { aberta: 'neutral', vencida: 'danger', paga: 'success', cancelada: 'neutral' } as const;

export type InvoiceState = keyof typeof states;

/** How an invoice stands, in the words of the client. */
export function InvoiceStateBadge({ state }: { state: InvoiceState }) {
    return <Badge tone={TONES[state]}>{states[state]}</Badge>;
}
