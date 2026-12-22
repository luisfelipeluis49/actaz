import { useRef } from 'react';

import { assistantText as text, assistenteText } from '../../i18n/assistente';
import { CitationList } from '../assistente/CitationList';
import { DraftLintHints } from '../assistente/DraftLintHints';
import type { RunItem } from '../assistente/session-types';
import { WorkflowRunBadge } from '../assistente/WorkflowRunBadge';
import { Swap } from '../motion';
import { cn } from '../ui/cn';
import { AnswerText } from './AnswerText';
import { swapButton, swapWords } from './styles';
import { useFoldedText } from './useFoldedText';

type AnswerProps = { run: Omit<RunItem, 'subtasks' | 'proposals'>; className?: string };

/** What a lawyer has to know before using the answer. */
function Warnings({ run }: Pick<AnswerProps, 'run'>) {
    const invented = run.fabricated_citations ?? [];
    return (
        <>
            {run.has_uncited_claims && (
                <p
                    role="note"
                    className="rounded-xl bg-warning-subtle px-3 py-2 text-xs leading-5 text-warning-emphasis"
                >
                    {assistenteText.uncitedNotice}
                </p>
            )}
            {invented.length > 0 && (
                <p
                    role="alert"
                    className="rounded-xl bg-danger-subtle px-3 py-2 text-xs leading-5 text-danger-emphasis"
                >
                    {assistenteText.fabricatedNotice} {invented.join(', ')}
                </p>
            )}
        </>
    );
}

/** The answer verbatim, its checklist, its warnings and its sources. Read only: the lawyer stays the author. */
export function Answer({ run, className }: AnswerProps) {
    const box = useRef<HTMLDivElement>(null);
    const answer = run.answer ?? '';
    const { long, folded, toggle } = useFoldedText(box, answer);
    return (
        <section aria-label={text.answer.title} className={cn('space-y-2.5', className)}>
            <WorkflowRunBadge run={run} />
            <AnswerText
                ref={box}
                answer={answer}
                citations={run.citations}
                className={cn('ax-foldable-text text-sm leading-[1.6]', folded && 'ax-folded-text')}
            />
            {long && (
                <button type="button" aria-expanded={!folded} onClick={toggle} className={swapButton}>
                    <Swap value={folded}>
                        <span className={swapWords}>{folded ? text.answer.more : text.answer.less}</span>
                    </Swap>
                </button>
            )}
            <DraftLintHints hints={run.draft_lint_hints} />
            <Warnings run={run} />
            <CitationList citations={run.citations} title={assistenteText.citationsTitle} />
        </section>
    );
}
