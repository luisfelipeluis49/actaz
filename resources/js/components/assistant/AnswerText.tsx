import { Link } from '@inertiajs/react';
import { Fragment, type RefObject } from 'react';

import { assistantText as text } from '../../i18n/assistente';
import type { CitationItem } from '../assistente/session-types';
import { cn } from '../ui/cn';
import { type AnswerBlock, normalizeMarker, parseAnswerBlocks } from './answerMarkdown';

/** "[processo:12]" names a source the agents read; "[sem fonte vinculada]" says there is none. */
const MARKER = /`*(\[(?:[a-z_áéíóúâêôãõç]+\s*:\s*[^\]\s]+|sem fonte vinculada)\])`*/i;
const BOLD = /(\*\*[^*]+\*\*)/;
/** Answers are prose, not code: the backticks a model puts around a word are dropped. */
const CODE = /`+([^`\n]+)`+/g;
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

function CitationPart({ words, citations }: { words: string; citations: CitationItem[] }) {
    if (words === UNLINKED) {
        return (
            <span className="rounded-md bg-warning-subtle px-1.5 py-0.5 text-xs whitespace-nowrap text-warning-emphasis">
                {text.answer.unlinked}
            </span>
        );
    }
    const key = normalizeMarker(words);
    const at = citations.findIndex((citation) => citation.ref_key === key);
    return at < 0 ? words : <Source citation={citations[at]} position={at + 1} />;
}

function InlineCitations({ text: value, citations }: { text: string; citations: CitationItem[] }) {
    return (
        <>
            {value.split(MARKER).map((words, i) => (
                <Fragment key={i}>
                    {i % 2 === 0 ? words.replace(CODE, '$1') : <CitationPart words={words} citations={citations} />}
                </Fragment>
            ))}
        </>
    );
}

function Inline({ text: value, citations }: { text: string; citations: CitationItem[] }) {
    return (
        <>
            {value.split(BOLD).map((part, i) =>
                i % 2 === 1 ? (
                    <strong key={i} className="font-semibold text-foreground">
                        <InlineCitations text={part.slice(2, -2)} citations={citations} />
                    </strong>
                ) : (
                    <InlineCitations key={i} text={part} citations={citations} />
                ),
            )}
        </>
    );
}

function BlockView({ block, citations }: { block: AnswerBlock; citations: CitationItem[] }) {
    if (block.kind === 'heading') {
        const Tag = block.level;
        const size = block.level === 'h4' ? 'text-[0.9375rem]' : 'text-sm';
        return (
            <Tag className={cn('pt-1 font-semibold text-foreground first:pt-0', size)}>
                <Inline text={block.text} citations={citations} />
            </Tag>
        );
    }
    if (block.kind === 'ul' || block.kind === 'ol') {
        const Tag = block.kind;
        const listStyle = block.kind === 'ul' ? 'list-disc' : 'list-decimal';
        return (
            <Tag className={cn(listStyle, 'space-y-1 pl-5')}>
                {block.items.map((item, i) => (
                    <li key={i}>
                        <Inline text={item} citations={citations} />
                    </li>
                ))}
            </Tag>
        );
    }
    return (
        <p className="whitespace-pre-wrap">
            <Inline text={block.text} citations={citations} />
        </p>
    );
}

type AnswerTextProps = {
    ref?: RefObject<HTMLDivElement | null>;
    answer: string;
    citations: CitationItem[];
    className?: string;
};

/** The answer as it was written, with headings, bold, lists and each source as a number that opens it. */
export function AnswerText({ ref, answer, citations, className }: AnswerTextProps) {
    const blocks = parseAnswerBlocks(answer);
    return (
        <div ref={ref} className={cn('space-y-2 break-words text-foreground', className)}>
            {blocks.map((block, i) => (
                <BlockView key={i} block={block} citations={citations} />
            ))}
        </div>
    );
}
