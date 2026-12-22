import type { CSSProperties, ReactNode } from 'react';

import { AttentionIcon } from '../../deadlines/DecisionSection';
import { publicationReviewStrings } from '../../deadlines/PublicationReviews';
import { cn } from '../../ui';
import { CheckIcon, KindIcon } from '../icons';
import { inReview, isDone, type ItemKind, kindOf, placeOf, timeOn } from '../kinds';
import { agendaStrings as t } from '../strings';
import type { AgendaItem } from '../types';
import { type Block, HOUR } from './layout';

const LOOKS: Record<ItemKind, string> = {
    hearing: 'bg-info-subtle text-info-emphasis',
    examination: 'bg-info-subtle text-info-emphasis',
    report_due: 'bg-info-subtle text-info-emphasis',
    appointment: 'bg-success-subtle text-success-emphasis',
    task: 'bg-neutral-subtle text-neutral-emphasis',
    fatal: 'bg-danger-subtle text-danger-emphasis',
    soft: 'bg-warning-subtle text-warning-emphasis',
};

/** One line of text, and the paddings above and below it. */
const LINE = 16;
const EDGES = 4;

type TileProps = { item: AgendaItem; day: string; onOpen: (item: AgendaItem) => void };

/** Everything a small tile has no room for. */
function inFull(item: AgendaItem, day: string): string {
    const review = inReview(item) && publicationReviewStrings.warning;
    const about = [timeOn(item, day), placeOf(item), item.case_title, item.responsible_name, review];
    return [`${t.kinds[kindOf(item)]}: ${item.title}`, ...about.filter(Boolean)].join('\n');
}

function Tile({ item, day, onOpen, className, children }: TileProps & { className: string; children: ReactNode }) {
    return (
        <button
            type="button"
            title={inFull(item, day)}
            onClick={() => onOpen(item)}
            className={cn(
                'ax-focus-ring w-full cursor-pointer overflow-hidden rounded-lg text-left text-xs leading-4 transition-[translate] duration-200 hover:-translate-y-px',
                isDone(item) ? 'bg-surface-subtle text-foreground-muted' : LOOKS[kindOf(item)],
                className,
            )}
        >
            <span className="sr-only">{t.kinds[kindOf(item)]}: </span>
            {children}
        </button>
    );
}

function TileIcon({ item }: { item: AgendaItem }) {
    if (inReview(item)) return <AttentionIcon className="size-3" />;
    if (isDone(item)) return <CheckIcon className="size-3" />;
    return <KindIcon kind={kindOf(item)} className="size-3" />;
}

/** A deadline, a task or a whole day away: it belongs to the day, not to an hour. */
export function UntimedTile(props: TileProps) {
    const { item, day } = props;
    const time = item.kind === 'appointment' && !item.all_day ? timeOn(item, day) : null;
    return (
        <Tile {...props} className="flex items-start gap-1 px-1.5 py-1">
            <span className="mt-0.5 shrink-0">
                <TileIcon item={item} />
            </span>
            <span className="line-clamp-2 min-w-0 font-medium wrap-anywhere">
                {item.title}
                {time && <span className="font-normal"> · {time}</span>}
                {isDone(item) && <span className="sr-only"> ({t.agenda.done})</span>}
                {inReview(item) && <span className="sr-only"> ({publicationReviewStrings.warning})</span>}
            </span>
        </Tile>
    );
}

/** A block as tall as the time it takes. Beside others it is narrow, so it keeps to the start and the name. */
export function TimedTile({ block, ...props }: Omit<TileProps, 'item'> & { block: Block }) {
    const { item, from, to, columns } = block;
    const alone = columns === 1;
    const lines = Math.floor((((to - from) / 60) * HOUR - 2 - EDGES) / LINE);
    const time = timeOn(item, props.day);
    const start = time?.slice(0, 5);
    const about = placeOf(item) ?? item.case_title;
    return (
        <Tile {...props} item={item} className={cn('flex h-full flex-col py-0.5', alone ? 'px-1.5' : 'px-1')}>
            {lines > 1 && <span className="shrink-0 truncate tabular-nums">{alone ? time : start}</span>}
            <span
                className="line-clamp-(--lines) min-w-0 wrap-anywhere"
                style={{ '--lines': Math.max(1, lines - 1) } as CSSProperties}
            >
                {lines === 1 && alone && <span className="tabular-nums">{start} </span>}
                <span className="font-semibold">{item.title}</span>
                {about && <span className="text-foreground-muted"> {about}</span>}
            </span>
        </Tile>
    );
}
