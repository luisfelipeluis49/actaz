import { type DragEvent, useRef, useState } from 'react';

import type { TaskCard, TaskStatus } from '../types';
import type { Move } from './useMoves';

/** The card on its way and the column under the pointer, if any. */
type Drag = { task: TaskCard; over: TaskStatus | null };

function laneUnder(event: DragEvent): TaskStatus | undefined {
    const target = event.target as Node;
    const element = target.nodeType === Node.ELEMENT_NODE ? (target as Element) : target.parentElement;
    return element?.closest<HTMLElement>('[data-lane]')?.dataset.lane as TaskStatus | undefined;
}

/** Native drag and drop. While a card is over a column it already stands there, where it would land. */
export function useCardDrag(move: Move) {
    const [drag, setDrag] = useState<Drag | null>(null);
    const picture = useRef(0);
    const stop = () => {
        cancelAnimationFrame(picture.current);
        setDrag(null);
    };

    const cardProps = (task: TaskCard) => ({
        draggable: true,
        onDragStart: (event: DragEvent) => {
            event.dataTransfer.setData('text/plain', String(task.id));
            event.dataTransfer.effectAllowed = 'move';
            /* One frame later: first the browser takes the picture of the card that follows the pointer. */
            picture.current = requestAnimationFrame(() => setDrag({ task, over: null }));
        },
        onDragEnd: stop,
    });

    const boardProps = drag && {
        onDragOver: (event: DragEvent) => {
            event.preventDefault();
            event.dataTransfer.dropEffect = 'move';
            const lane = laneUnder(event);
            if (lane && lane !== drag.over) setDrag({ ...drag, over: lane });
        },
        onDragLeave: (event: DragEvent) => {
            const inside = event.currentTarget.contains(event.relatedTarget as Node | null);
            if (!inside) setDrag({ ...drag, over: null });
        },
        onDrop: (event: DragEvent) => {
            event.preventDefault();
            if (drag.over) move(drag.task, drag.over);
            stop();
        },
    };

    return { drag, cardProps, boardProps };
}
