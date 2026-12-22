import { router } from '@inertiajs/react';
import { type RefObject, useState } from 'react';

import { useToast } from '../../../ui';
import { staying } from '../forms/staying';
import { useFocusOnNext } from '../forms/useFocusOnNext';
import { RECONCILIATION_URL, type StatementLine } from './lines';

export type LineAction = 'conciliar' | 'desfazer' | 'reativar';

const FAILED: Record<LineAction, string> = {
    conciliar: 'A linha não foi conciliada',
    desfazer: 'A conciliação não foi desfeita',
    reativar: 'A linha não foi reativada',
};

/** What a press on a row does at once, and the row that is waiting for the answer. */
export function useLineActions(table: RefObject<HTMLElement | null>, lines: StatementLine[]) {
    const { notify } = useToast();
    const [busy, setBusy] = useState<number | null>(null);
    useFocusOnNext(table, lines);
    const act = (action: LineAction, line: StatementLine, data = {}) => {
        setBusy(line.id);
        router.post(`${RECONCILIATION_URL}/linhas/${line.id}/${action}`, data, {
            ...staying(),
            onError: (errors) =>
                notify({ tone: 'danger', title: FAILED[action], description: Object.values(errors).join(' ') }),
            onFinish: () => setBusy(null),
        });
    };
    return { act, busy };
}
