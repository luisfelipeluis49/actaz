import { Link } from '@inertiajs/react';
import { Fragment, type RefObject } from 'react';

import { assistantText as text } from '../../i18n/assistente';
import type { CitationItem } from '../assistente/session-types';
import { cn } from '../ui/cn';

/** "[processo:12]" names a source the agents read; "[sem fonte vinculada]" says there is none. */
const MARKER = /(\[(?:[a-z_]+:[^\]\s]+|sem fonte vinculada)\])/;
const UNLINKED = '[sem fonte vinculada]';

function Source({ citation, position }: { citation: CitationItem; position: number }) {
    return (
        <Link
            href={citation.href}
            title={citation.label}
            aria-label={text.answer.source(position, citation.label)}
            className="ax-focus-ring mx-px inline-grid h-4 min-w-4 place-items-center rounded-full bg-foreground/9 px-1 align-[1px] text-[0.6875rem] leading-none font-medium text-foreground tabular-nums transition-colors duration-150 hover:bg-foreground/18"
        >
            {position}
        </Link>
    );
}

function Part({ words, citations }: { words: string; citations: CitationItem[] }) {
    if (words === UNLINKED) {
        return (
            <span className="rounded-md bg-warning-subtle px-1.5 py-0.5 text-xs whitespace-nowrap text-warning-emphasis">
                {text.answer.unlinked}
            </span>
        );
    }
    const at = citations.findIndex((citation) => `[${citation.ref_key}]` === words);
    return at < 0 ? words : <Source citation={citations[at]} position={at + 1} />;
}

type AnswerTextProps = {
    ref?: RefObject<HTMLDivElement | null>;
    answer: string;
    citations: CitationItem[];
    className?: string;
};

/** The answer as it was written, with each source it names as a number that opens it. */
export function AnswerText({ ref, answer, citations, className }: AnswerTextProps) {
    return (
        <div ref={ref} className={cn('break-words whitespace-pre-wrap text-foreground', className)}>
            {answer.split(MARKER).map((words, i) => (
                <Fragment key={i}>{i % 2 === 0 ? words : <Part words={words} citations={citations} />}</Fragment>
            ))}
        </div>
    );
}
