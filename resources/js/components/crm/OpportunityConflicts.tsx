import { Link } from '@inertiajs/react';
import { useState } from 'react';
import { conflictText as text } from '../../i18n/crm';
import { ConflictEditor } from './ConflictEditor';
import type { Hit, Report } from './useConflictEditor';

export interface ConflictBlock extends Report {
    message: string;
}

export function readConflictBlock(data: unknown): ConflictBlock | null {
    if (typeof data !== 'object' || !data || !('hits' in data) || !Array.isArray(data.hits)) return null;
    return data as ConflictBlock;
}

function HitItem({ hit: { kind, source, name, case_id, cleared } }: { hit: Hit }) {
    return (
        <li>
            {case_id ? (
                <Link
                    href={`/erp/juridico/cases/${case_id}`}
                    className="ax-focus-ring rounded-sm underline underline-offset-2"
                >
                    {name}
                </Link>
            ) : (
                name
            )}
            {source !== 'sealed_case' && (
                <span>
                    {name && ' · '}
                    {text[source]}
                </span>
            )}
            {kind && <span> · {kind === 'document' ? text.documentMatch : text[kind]}</span>}
            {cleared && <span> · {text.cleared}</span>}
        </li>
    );
}

function headline(report: Report, alert: string | null | undefined) {
    if (alert) return alert;
    if (report.unresolved) return text.possible;
    return report.hits.length ? text.clearedStatus : text.noHits;
}

export function ConflictResults({ report, message }: { report: Report; message?: string }) {
    const alert = message ?? report.message;
    return (
        <div className="space-y-2 text-sm">
            <div
                role={report.unresolved ? 'alert' : 'status'}
                className={
                    report.unresolved
                        ? 'space-y-2 rounded-control border border-danger bg-danger-subtle p-3 text-danger-emphasis'
                        : 'space-y-2 text-foreground-muted'
                }
            >
                <p className="font-medium">{headline(report, alert)}</p>
                {report.unresolved && !alert && <p>{text.review}</p>}
                {report.hits.length > 0 && (
                    <ul className="list-disc space-y-2 pl-5">
                        {report.hits.map((hit, index) => (
                            <HitItem key={index} hit={hit} />
                        ))}
                    </ul>
                )}
            </div>
            {!report.similar_names_available && !report.message && (
                <p className="text-foreground-muted">{text.noSimilarity}</p>
            )}
        </div>
    );
}

export default function OpportunityConflicts({
    opportunityId,
    title,
    onChecked,
}: {
    opportunityId: number;
    title: string;
    onChecked?: () => void;
}) {
    const [open, setOpen] = useState(false);
    return (
        <details onToggle={(event) => setOpen(event.currentTarget.open)}>
            <summary className="ax-focus-ring min-h-8 cursor-pointer rounded-sm py-1 font-medium text-foreground underline underline-offset-2">
                {text.details}
                <span className="sr-only"> · {title}</span>
            </summary>
            {open && <ConflictEditor opportunityId={opportunityId} onChecked={onChecked} />}
        </details>
    );
}
