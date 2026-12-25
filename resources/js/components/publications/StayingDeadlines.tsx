import { Notice } from '../ui';
import { formatPlainDateBR } from '../deadlines/CalculationTrail';

/** An open deadline made from the publication, as the server sends it. */
export interface OpenDeadline {
    id: number;
    legal_case_id: number;
    title: string;
    fatal_deadline: string;
    assignee_name: string | null;
    client_sees: boolean;
}

/** Those that a change to `caseId` leaves behind; none while the case is not being changed. */
export function stayingBehind(deadlines: OpenDeadline[], caseId: string, current: number | null): OpenDeadline[] {
    if (caseId === '' || Number(caseId) === current) return [];
    return deadlines.filter(({ legal_case_id }) => legal_case_id !== Number(caseId));
}

/** Said before saving: the publication moves, its deadlines do not (#519). */
export function StayingDeadlines({ deadlines }: { deadlines: OpenDeadline[] }) {
    if (deadlines.length === 0) return null;
    return (
        <Notice tone="warning" role="status" title="Estes prazos ficam no processo em que estão">
            <ul className="mt-1 space-y-2">
                {deadlines.map(({ id, title, fatal_deadline, assignee_name, client_sees }) => (
                    <li key={id} className="wrap-anywhere">
                        <span className="font-medium">{title}</span>
                        <span className="block tabular-nums">Prazo fatal: {formatPlainDateBR(fatal_deadline)}</span>
                        <span className="block">Responsável: {assignee_name ?? 'ninguém'}</span>
                        <span className="block">
                            {client_sees
                                ? 'O cliente desse processo vê este prazo no portal; ele deixa de ver até alguém conferir.'
                                : 'O cliente desse processo não vê este prazo no portal.'}
                        </span>
                    </li>
                ))}
            </ul>
            <p className="mt-2">Vincular não move, não cancela e não altera prazos. Depois, confira cada um.</p>
        </Notice>
    );
}
