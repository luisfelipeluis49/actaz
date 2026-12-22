import { type MouseEvent, type ReactNode, useRef } from 'react';

import { Thumb, type ThumbTrail } from '@/components/motion';
import { cn, GlassSurface } from '@/components/ui';

import { useReadingPart } from './useReadingPart';

export interface CasePart {
    /** The part's address in the page: `#andamentos`. */
    id: string;
    label: string;
    /** How many things in it wait for someone. */
    count?: number;
    content: ReactNode;
}

const LINK =
    'ax-focus-ring relative inline-flex h-8 shrink-0 items-center rounded-pill px-3 text-[0.8125rem] font-medium whitespace-nowrap transition-colors';

function PartLink({
    part: { id, label, count },
    current,
    trail,
    onGo,
}: {
    part: CasePart;
    current: boolean;
    trail: ThumbTrail;
    onGo: (id: string) => void;
}) {
    const go = (event: MouseEvent) => {
        event.preventDefault();
        onGo(id);
    };
    return (
        <a
            href={`#${id}`}
            aria-current={current ? 'location' : undefined}
            onClick={go}
            className={cn(LINK, current ? 'text-foreground' : 'text-foreground-muted hover:text-foreground')}
        >
            {current && <Thumb trail={trail} className="absolute inset-0 rounded-pill bg-foreground/8" />}
            <span className="relative">
                {label}
                {Boolean(count) && <span className="ml-1.5 text-xs font-normal tabular-nums opacity-80">{count}</span>}
            </span>
        </a>
    );
}

/**
 * The parts of a long record under each other, and a row of their names that stays in sight: its
 * mark follows the part being read. One list makes both, so a name never points to nothing.
 */
export default function CaseParts({ label, parts }: { label: string; parts: CasePart[] }) {
    const [current, go] = useReadingPart(parts.map(({ id }) => id));
    const trail: ThumbTrail = useRef(null);
    return (
        <div>
            <GlassSurface
                as="nav"
                aria-label={label}
                className="sticky top-19 z-20 -mx-1 mb-6 flex w-fit max-w-[calc(100%+0.5rem)] gap-0.5 overflow-x-auto rounded-pill p-1 [scrollbar-width:none]"
            >
                {parts.map((part) => (
                    <PartLink key={part.id} part={part} current={part.id === current} trail={trail} onGo={go} />
                ))}
            </GlassSurface>
            <div className="@container space-y-10">
                {parts.map(({ id, content }) => (
                    <div key={id} id={id} className="scroll-mt-34 space-y-6">
                        {content}
                    </div>
                ))}
            </div>
        </div>
    );
}
