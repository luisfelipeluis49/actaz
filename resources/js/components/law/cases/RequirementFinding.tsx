import { useState } from 'react';

import { formatIsoDateBR, formatTimestampBR } from '../../../i18n/cases';
import { documentValidationPtBR as t } from '../../../i18n/documentValidation';
import type { ValidationResultView } from '../CaseDocumentRequirements';

const labelOf = (labels: Record<string, string>, value: string) => labels[value] ?? value;

function FindingFacts({ result }: { result: ValidationResultView }) {
    return (
        <div className="flex flex-wrap gap-x-4 gap-y-1 text-foreground-muted">
            <span>
                {t.detectedKindLabel}: {result.detected_kind_label}
            </span>
            <span>
                {t.legibilityFieldLabel}: {labelOf(t.legibilityLabels, result.legibility)}
            </span>
            <span>{labelOf(t.holderLabels, result.holder_name_matches)}</span>
            <span>
                {t.completenessFieldLabel}: {labelOf(t.completenessLabels, result.completeness)}
            </span>
            <span>
                {t.confidenceFieldLabel}: {labelOf(t.confidenceLabels, result.confidence)}
            </span>
            {result.detected_issue_date && (
                <span>
                    {t.issueDateFieldLabel}: {formatIsoDateBR(result.detected_issue_date)}
                </span>
            )}
            {result.age_days !== null && (
                <span>
                    {t.ageFieldLabel}: {t.ageLabel(result.age_days)}
                </span>
            )}
        </div>
    );
}

/** The latest AI validation finding (#29): outcome, summary, extracted facts and issues. */
export function LatestFinding({ result }: { result: ValidationResultView }) {
    return (
        <div className="space-y-1.5 rounded-control border border-border bg-surface-subtle p-3 text-xs">
            <div className="flex flex-wrap items-center justify-between gap-2">
                <span className="font-semibold text-foreground">
                    {t.findingTitle}: {labelOf(t.outcomeLabels, result.outcome)}
                </span>
                <span className="text-foreground-muted tabular-nums">{formatTimestampBR(result.created_at)}</span>
            </div>
            {result.summary && <p className="text-foreground">{result.summary}</p>}
            <FindingFacts result={result} />
            {result.issues.length > 0 && (
                <ul className="list-disc space-y-0.5 pl-5 text-warning-emphasis">
                    {result.issues.map((issue, idx) => (
                        <li key={idx}>{issue}</li>
                    ))}
                </ul>
            )}
        </div>
    );
}

/** Earlier validation runs, collapsed by default. */
export function FindingHistory({ history }: { history: ValidationResultView[] }) {
    const [open, setOpen] = useState(false);
    return (
        <div>
            <button
                type="button"
                onClick={() => setOpen((v) => !v)}
                className="ax-focus-ring rounded-control text-xs font-medium text-primary hover:underline"
            >
                {t.historyTitle} ({history.length})
            </button>
            {open && (
                <ul className="mt-2 space-y-1.5 border-l-2 border-border pl-3 text-xs text-foreground-muted">
                    {history.map((item) => (
                        <li key={item.id}>
                            <span className="font-medium">{labelOf(t.outcomeLabels, item.outcome)}</span> ·{' '}
                            {item.detected_kind_label} · {formatTimestampBR(item.created_at)}
                            {item.issues.length > 0 ? ` — ${item.issues.join('; ')}` : ''}
                        </li>
                    ))}
                </ul>
            )}
        </div>
    );
}
