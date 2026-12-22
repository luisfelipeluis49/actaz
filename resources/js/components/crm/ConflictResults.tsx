import { Link } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { conflictText as text } from '../../i18n/crm';
import { Notice, type NoticeTone } from '../ui';
import type { Hit, Report } from './useConflictEditor';

export interface ConflictBlock extends Report {
    message: string;
}

/** The report the server sends with a 409 when it refuses to win an opportunity. */
export function readConflictBlock(data: unknown): ConflictBlock | null {
    if (typeof data !== 'object' || !data || !('hits' in data) || !Array.isArray(data.hits)) return null;
    return data as ConflictBlock;
}

/** Where the name was found and how it matches: "Parte contrária em processo, nome igual". */
function reasonsOf({ kind, source, cleared }: Hit): string {
    return [
        source !== 'sealed_case' && text[source],
        kind && (kind === 'document' ? text.documentMatch : text[kind]),
        cleared && text.cleared,
    ]
        .filter(Boolean)
        .join(' · ');
}

function HitItem({ hit }: { hit: Hit }) {
    const { name, case_id } = hit;
    return (
        <li className="py-1.5 [overflow-wrap:anywhere]">
            {case_id ? (
                <Link
                    href={`/erp/juridico/cases/${case_id}`}
                    className="ax-focus-ring rounded-sm font-medium underline underline-offset-2"
                >
                    {name}
                </Link>
            ) : (
                <span className="font-medium">{name}</span>
            )}
            <span className="block text-xs">{reasonsOf(hit)}</span>
        </li>
    );
}

function headline(report: Report, alert: string | null | undefined): [NoticeTone, string] {
    if (alert) return [report.unresolved ? 'danger' : 'neutral', alert];
    if (report.unresolved) return ['danger', text.possible];
    return ['success', report.hits.length ? text.clearedStatus : text.noHits];
}

type ResultsProps = {
    report: Report;
    message?: string;
    /** What the reader can do about it. */
    action?: ReactNode;
};

/** The result of a check for conflicts of interest. */
export function ConflictResults({ report, message, action }: ResultsProps) {
    const alert = message ?? report.message;
    const [tone, title] = headline(report, alert);
    return (
        <div className="space-y-2 text-sm">
            <Notice tone={tone} title={title} action={action} role={report.unresolved ? 'alert' : 'status'}>
                {report.unresolved && !alert && <p>{text.review}</p>}
                {report.hits.length > 0 && (
                    <ul className="mt-1.5 divide-y divide-current/15">
                        {report.hits.map((hit, index) => (
                            <HitItem key={index} hit={hit} />
                        ))}
                    </ul>
                )}
            </Notice>
            {!report.similar_names_available && !report.message && (
                <p className="text-xs text-foreground-muted">{text.noSimilarity}</p>
            )}
        </div>
    );
}
