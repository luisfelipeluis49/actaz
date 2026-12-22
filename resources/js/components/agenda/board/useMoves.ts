import { router } from '@inertiajs/react';
import { useState } from 'react';

import { useToast } from '../../ui';
import { agendaStrings as t } from '../strings';
import type { TaskCard, TaskStatus } from '../types';

export type Move = (task: TaskCard, status: TaskStatus) => void;

/**
 * Moving a card between the columns. It stands in its new column at once and goes back if the server
 * refuses. `news` says it to whoever cannot see the board.
 */
export function useMoves(tasks: TaskCard[]) {
    const [moves, setMoves] = useState<Record<number, TaskStatus>>({});
    const [last, setLast] = useState<number | null>(null);
    const [news, setNews] = useState('');
    const { notify } = useToast();

    const move: Move = (task, status) => {
        if (task.status === status) return;
        setMoves((others) => ({ ...others, [task.id]: status }));
        setLast(task.id);
        const url = `/erp/agenda/tasks/${task.id}/status`;
        router.patch(
            url,
            { status },
            {
                preserveScroll: true,
                preserveState: true,
                onSuccess: () => setNews(t.board.moved(task.title, t.statuses[status])),
                onError: () => notify({ tone: 'danger', title: t.board.notMoved }),
                /* A second move interrupts the wait for the first; the last answer has the truth about both. */
                onFinish: ({ interrupted }) => {
                    if (!interrupted) setMoves({});
                },
            },
        );
    };

    const shown = tasks.map((task) => ({ ...task, status: moves[task.id] ?? task.status }));
    return { shown, move, last, news };
}
