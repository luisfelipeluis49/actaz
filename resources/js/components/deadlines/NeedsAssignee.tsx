import { Link } from '@inertiajs/react';

import { Notice } from '../ui';
import { formatPlainDateBR } from './calculation';
import { linkClass } from './surface';

/** The deadlines nobody can answer for: how many, and the nearest of them. */
export interface Waiting {
    total: number;
    nearest: { id: number; title: string; case_label: string; fatal_deadline: string }[];
}

/** "Prazos", with only the deadlines that need a responsible person. */
export const WAITING_LIST = '/erp/juridico/prazos?needs_assignee=true';

/**
 * Deadlines without a responsible person, or with one who can no longer do the work (#519). It never says why: on a
 * sealed case the reason would tell who has access. `listed` when the list below shows exactly these.
 */
export function NeedsAssignee({ waiting: { total, nearest }, listed }: { waiting: Waiting; listed: boolean }) {
    if (total === 0) return null;
    return (
        <Notice
            tone="warning"
            titleAs="h2"
            title={total === 1 ? '1 prazo precisa de responsável' : `${total} prazos precisam de responsável`}
        >
            <p className="mt-0.5">
                Ninguém responde por {total === 1 ? 'ele' : 'eles'}, ou quem respondia não pode mais. Escolha uma
                pessoa.
            </p>
            {!listed && (
                <ul className="mt-2 space-y-1.5">
                    {nearest.map(({ id, title, case_label, fatal_deadline }) => (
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
            )}
            {!listed && total > nearest.length && (
                <p className="mt-2">
                    <Link href={WAITING_LIST} className={linkClass}>
                        Ver os {total} prazos
                    </Link>
                </p>
            )}
        </Notice>
    );
}
