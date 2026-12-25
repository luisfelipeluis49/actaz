import { Link } from '@inertiajs/react';

import { Notice } from '../../ui';
import { formatPlainDateBR } from '../calculation';
import { linkClass } from '../surface';
import type { DeadlineDetail, PendingDecision } from './types';

const inBR = (date: string | null) => (date ? formatPlainDateBR(date) : 'outra data');

/** What is in question; the date is the one the deadline would have. */
const QUESTION: Record<PendingDecision['kind'], (date: string | null) => string> = {
    publication_cancelled: () => 'A publicação que gerou este prazo foi cancelada.',
    publication_changed: () => 'A publicação que gerou este prazo foi alterada.',
    calendar_proposal: (date) => `O calendário forense mudou e a proposta de novo prazo fatal é ${inBR(date)}.`,
    portal_date: (date) =>
        `O mesmo ato teve ciência no portal. Contado também por ela, o prazo fatal seria ${inBR(date)}.`,
};

const LINK: Record<PendingDecision['kind'], string> = {
    publication_cancelled: 'Ver a revisão da publicação',
    publication_changed: 'Ver a revisão da publicação',
    calendar_proposal: 'Ver a proposta em Prazos',
    portal_date: '',
};

/** The date can only be changed while the work is open, and never again after the double check (#519). */
function advice(status: DeadlineDetail['workflow_status']) {
    return status === 'filed'
        ? 'Depois da conferência a data não muda mais. Se ela estiver errada, devolva o protocolo para correção.'
        : 'Confira a data e, se for o caso, corrija o prazo.';
}

type Props = { deadline: DeadlineDetail; pending: PendingDecision[]; className?: string };

/** The date of this deadline is in question: said on its page and again to whoever checks the protocol. */
export function PendingDecisions({ deadline, pending, className }: Props) {
    if (pending.length === 0) return null;
    return (
        <Notice tone="warning" title="Falta uma decisão sobre a data deste prazo" className={className}>
            <ul className="mt-1 space-y-1">
                {pending.map(({ kind, fatal_deadline, href }) => (
                    <li key={`${kind}-${href}-${fatal_deadline}`}>
                        {QUESTION[kind](fatal_deadline)}{' '}
                        {href && (
                            <Link href={href} className={linkClass}>
                                {LINK[kind]}
                            </Link>
                        )}
                    </li>
                ))}
            </ul>
            <p className="mt-1.5">
                Prazo fatal em vigor: {formatPlainDateBR(deadline.fatal_deadline)}. {advice(deadline.workflow_status)}
            </p>
        </Notice>
    );
}
