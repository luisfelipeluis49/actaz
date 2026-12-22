import { formatIsoDateBR, formatTimestampBR } from '../../../i18n/cases';
import { documentValidationPtBR as t } from '../../../i18n/documentValidation';
import type { ValidationResultView } from '../CaseDocumentRequirements';

const labelOf = (labels: Record<string, string>, value: string) => labels[value] ?? value;

function findingFacts(result: ValidationResultView): string[] {
    const { detected_issue_date, age_days } = result;
    return [
        `${t.detectedKindLabel}: ${result.detected_kind_label}`,
        `${t.legibilityFieldLabel}: ${labelOf(t.legibilityLabels, result.legibility)}`,
        labelOf(t.holderLabels, result.holder_name_matches),
        `${t.completenessFieldLabel}: ${labelOf(t.completenessLabels, result.completeness)}`,
        `${t.confidenceFieldLabel}: ${labelOf(t.confidenceLabels, result.confidence)}`,
        ...(detected_issue_date ? [`${t.issueDateFieldLabel}: ${formatIsoDateBR(detected_issue_date)}`] : []),
        ...(age_days === null ? [] : [`${t.ageFieldLabel}: ${t.ageLabel(age_days)}`]),
    ];
}

/** The latest AI validation finding (#29): outcome, summary, extracted facts and issues. */
export function LatestFinding({ result }: { result: ValidationResultView }) {
    return (
        <div className="space-y-2 rounded-control bg-surface-subtle p-3.5 text-[0.8125rem]">
            <div className="flex flex-wrap items-baseline justify-between gap-2">
                <span className="font-semibold text-foreground">
                    {t.findingTitle}: {labelOf(t.outcomeLabels, result.outcome)}
                </span>
                <span className="text-xs text-foreground-muted tabular-nums">
                    {formatTimestampBR(result.created_at)}
                </span>
            </div>
            {result.summary && <p className="text-foreground">{result.summary}</p>}
            <ul className="flex flex-wrap gap-x-4 gap-y-1 text-foreground-muted">
                {findingFacts(result).map((fact) => (
                    <li key={fact}>{fact}</li>
                ))}
            </ul>
            {result.issues.length > 0 && (
                <ul className="list-disc space-y-0.5 pl-5 text-warning-emphasis">
                    {result.issues.map((issue) => (
                        <li key={issue}>{issue}</li>
                    ))}
                </ul>
            )}
        </div>
    );
}

/** Earlier validation runs, the latest first. */
export function FindingHistory({ history }: { history: ValidationResultView[] }) {
    return (
        <ul className="space-y-1.5 border-l border-border pl-3.5 text-xs text-foreground-muted">
            {history.map((item) => (
                <li key={item.id}>
                    <span className="font-medium text-foreground">{labelOf(t.outcomeLabels, item.outcome)}</span> ·{' '}
                    {item.detected_kind_label} · {formatTimestampBR(item.created_at)}
                    {item.issues.length > 0 ? `: ${item.issues.join('; ')}` : ''}
                </li>
            ))}
        </ul>
    );
}
