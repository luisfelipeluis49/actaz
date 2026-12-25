import { Link } from '@inertiajs/react';

import { Notice } from '../ui';
import { formatPlainDateBR } from './calculation';
import { linkClass } from './surface';

export interface RecountRow {
    id: number;
    title: string;
    case_label: string;
    fatal_deadline: string;
    /** The fatal date of the criminal count, or `null` when it can't be counted from the stored facts. */
    criminal_fatal_date: string | null;
}

function dates({ fatal_deadline, criminal_fatal_date }: RecountRow): string {
    const now = `prazo fatal ${formatPlainDateBR(fatal_deadline)}`;
    if (criminal_fatal_date === null) return `${now}; confira os dados para refazer a contagem`;
    return `${now}; em dias corridos, ${formatPlainDateBR(criminal_fatal_date)}`;
}

/** Open deadlines of criminal cases counted by the CPC (#519). Nothing changes until a person corrects each one. */
export function CivilInCriminal({ deadlines }: { deadlines: RecountRow[] }) {
    if (deadlines.length === 0) return null;
    const one = deadlines.length === 1;
    return (
        <Notice
            tone="danger"
            titleAs="h2"
            title={
                one
                    ? '1 prazo de processo penal está contado em dias úteis'
                    : `${deadlines.length} prazos de processos penais estão contados em dias úteis`
            }
        >
            <p className="mt-0.5">
                No processo penal os prazos correm em dias corridos (art. 798 CPP) e podem vencer antes. Confira e
                corrija cada um: nenhuma data muda sozinha.
            </p>
            <ul className="mt-2 space-y-1.5">
                {deadlines.map((row) => (
                    <li key={row.id} className="wrap-anywhere">
                        <Link href={`/erp/juridico/prazos/${row.id}/correcao?contagem=penal`} className={linkClass}>
                            {row.title}
                        </Link>{' '}
                        <span className="tabular-nums">
                            ({row.case_label}), {dates(row)}
                        </span>
                    </li>
                ))}
            </ul>
        </Notice>
    );
}
