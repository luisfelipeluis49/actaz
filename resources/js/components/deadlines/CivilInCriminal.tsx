import { Link } from '@inertiajs/react';

import { Notice } from '../ui';
import { formatPlainDateBR } from './calculation';
import { linkClass } from './surface';

export interface RecountRow {
    id: number;
    title: string;
    case_label: string;
    fatal_deadline: string;
}

const rowPath = (id: number, canCorrect: boolean) =>
    canCorrect ? `/erp/juridico/prazos/${id}/correcao?contagem=penal` : `/erp/juridico/prazos/${id}`;

/** Open deadlines of criminal cases counted by the CPC (#519). Nothing changes until a person corrects each one. */
export function CivilInCriminal({ deadlines, canCorrect }: { deadlines: RecountRow[]; canCorrect: boolean }) {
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
                No processo penal os prazos correm em dias corridos (art. 798 CPP) e podem vencer antes. Nenhuma data
                muda sozinha: {canCorrect ? 'confira e corrija cada um.' : 'avise quem cuida de cada um.'}
            </p>
            <ul className="mt-2 space-y-1.5">
                {deadlines.map((row) => (
                    <li key={row.id} className="wrap-anywhere">
                        <Link href={rowPath(row.id, canCorrect)} className={linkClass}>
                            {row.title}
                        </Link>{' '}
                        <span className="tabular-nums">
                            ({row.case_label}), prazo fatal {formatPlainDateBR(row.fatal_deadline)}; confira a duração:
                            no processo penal os prazos são outros
                        </span>
                    </li>
                ))}
            </ul>
        </Notice>
    );
}
