import { draftLintText as text } from '../../i18n/draftLint';
import { Badge } from '../ui';
import type { DraftLintHint } from './session-types';

function HintItem({ hint }: { hint: DraftLintHint }) {
    return (
        <li
            data-draft-lint-hint={hint.rule_id}
            className="space-y-1.5 rounded-control border border-border bg-surface p-3"
        >
            <div className="flex flex-wrap items-center gap-2">
                <Badge tone="warning">{hint.rule_label}</Badge>
                <span className="text-xs font-medium text-foreground-muted" data-draft-lint-line>
                    {text.lineLabel(hint.line)}
                </span>
            </div>
            <blockquote
                aria-label={text.excerptLabel}
                className="border-l-2 border-warning-emphasis pl-2 text-sm break-words whitespace-pre-wrap"
            >
                <mark data-draft-lint-excerpt className="rounded-sm bg-warning-subtle px-0.5 text-warning-emphasis">
                    {hint.excerpt}
                </mark>
            </blockquote>
            <p className="text-xs text-foreground">{hint.explanation}</p>
        </li>
    );
}

/**
 * Advisory, read-only editorial checklist for an agent draft (#219). It only points at spans
 * for the lawyer to review; it never rewrites the draft.
 */
export function DraftLintHints({ hints }: { hints?: DraftLintHint[] | null }) {
    if (!hints || hints.length === 0) {
        return null;
    }
    return (
        <details data-draft-lint className="group rounded-control border border-border bg-surface-subtle text-sm">
            <summary className="cursor-pointer rounded-control px-3 py-2 font-medium text-foreground focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none">
                {text.summaryTitle} — {text.summaryCount(hints.length)}
            </summary>
            <div className="space-y-2 px-3 pb-3">
                <p role="note" className="text-xs text-foreground-muted">
                    {text.authorshipNote}
                </p>
                <ul aria-label={text.listLabel} className="space-y-2">
                    {hints.map((hint) => (
                        <HintItem key={`${hint.rule_id}-${hint.start}-${hint.end}`} hint={hint} />
                    ))}
                </ul>
            </div>
        </details>
    );
}
