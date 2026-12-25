import { Link } from '@inertiajs/react';

import { Notice } from '../ui';
import { formatPlainDateBR } from './calculation';
import { linkClass } from './surface';

export interface WaitingRow {
    id: number;
    title: string;
    case_label: string;
    fatal_deadline: string;
}

/**
 * Deadlines whose responsible person can no longer do the work (#519). It never says why: on a sealed case the
 * reason would tell who has access.
 */
export function NeedsAssignee({ deadlines }: { deadlines: WaitingRow[] }) {
    if (deadlines.length === 0) return null;
    const one = deadlines.length === 1;
    return (
        <Notice
            tone="warning"
            titleAs="h2"
            title={
                one ? '1 prazo precisa de novo responsável' : `${deadlines.length} prazos precisam de novo responsável`
            }
        >
            <p className="mt-0.5">A pessoa indicada não pode mais cuidar {one ? 'dele' : 'deles'}. Escolha outra.</p>
            <ul className="mt-2 space-y-1.5">
                {deadlines.map(({ id, title, case_label, fatal_deadline }) => (
                    <li key={id} className="wrap-anywhere">
                        <Link href={`/erp/juridico/prazos/${id}`} className={linkClass}>
                            {title}
                        </Link>{' '}
                        <span className="tabular-nums">
                            ({case_label}), prazo fatal {formatPlainDateBR(fatal_deadline)}
                        </span>
                    </li>
                ))}
            </ul>
        </Notice>
    );
}
