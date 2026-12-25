import { Link } from '@inertiajs/react';
import { useState } from 'react';

import { Button, Notice } from '../ui';
import { formatPlainDateBR } from './calculation';
import { linkClass } from './surface';

/** Civil counts in cases without a practice area: how many, and the nearest of them. */
export interface WithoutArea {
    total: number;
    can_edit_cases: boolean;
    nearest: { id: number; legal_case_id: number; title: string; case_label: string; fatal_deadline: string }[];
}

const FIRST_SHOWN = 3;

type Row = WithoutArea['nearest'][number];

function DeadlineLine({ row, canEdit }: { row: Row; canEdit: boolean }) {
    return (
        <li className="wrap-anywhere">
            <Link href={`/erp/juridico/prazos/${row.id}`} className={linkClass}>
                {row.title}
            </Link>{' '}
            <span className="tabular-nums">
                ({row.case_label}), prazo fatal {formatPlainDateBR(row.fatal_deadline)}
            </span>
            {canEdit && (
                <>
                    {' · '}
                    <Link
                        href={`/erp/juridico/cases/${row.legal_case_id}/editar`}
                        aria-label={`Informar a área do processo ${row.case_label}`}
                        className={linkClass}
                    >
                        Informar a área
                    </Link>
                </>
            )}
        </li>
    );
}

/** Nobody knows whether these cases are criminal, where a civil count is too late (#519). */
export function CivilWithoutArea({ found: { total, can_edit_cases, nearest } }: { found: WithoutArea }) {
    const [all, setAll] = useState(false);
    if (total === 0) return null;
    const rows = all ? nearest : nearest.slice(0, FIRST_SHOWN);
    return (
        <Notice
            tone="warning"
            titleAs="h2"
            title={
                total === 1
                    ? '1 prazo está em processo sem área de atuação'
                    : `${total} prazos estão em processos sem área de atuação`
            }
        >
            <p className="mt-0.5">
                Estão contados em dias úteis (CPC). Se o processo for penal, o prazo corre em dias corridos (art. 798
                CPP) e pode vencer antes. Informe a área de cada processo.
            </p>
            <ul className="mt-2 space-y-1.5">
                {rows.map((row) => (
                    <DeadlineLine key={row.id} row={row} canEdit={can_edit_cases} />
                ))}
            </ul>
            {nearest.length > FIRST_SHOWN && (
                <Button
                    variant="ghost"
                    size="sm"
                    aria-expanded={all}
                    className="mt-1 -ml-3.5"
                    onClick={() => setAll(!all)}
                >
                    {all
                        ? 'Mostrar menos'
                        : `Mostrar ${nearest.length < total ? `os ${nearest.length} mais próximos` : `os ${total}`}`}
                </Button>
            )}
        </Notice>
    );
}
