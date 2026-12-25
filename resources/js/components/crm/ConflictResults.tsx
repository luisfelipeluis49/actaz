import type { ReactNode } from 'react';

import { conflictText as text } from '../../i18n/crm';
import { Notice, type NoticeTone } from '../ui';
import { ConflictPeople, type ConflictSubject } from './ConflictPeople';
import type { Report } from './useConflictEditor';

export interface ConflictBlock extends Report {
    message: string;
}

/** The report the server sends with a 409 when it refuses to win an opportunity. */
export function readConflictBlock(data: unknown): ConflictBlock | null {
    if (typeof data !== 'object' || !data || !('hits' in data) || !Array.isArray(data.hits)) return null;
    return data as ConflictBlock;
}

function headline(report: Report, subject: ConflictSubject, alert: string | null | undefined): [NoticeTone, string] {
    if (alert) return [report.unresolved ? 'danger' : 'neutral', alert];
    if (report.unresolved) return ['danger', text.possible];
    return ['success', report.hits.length ? text[subject].released : text.noHits];
}

type ResultsProps = {
    report: Report;
    subject?: ConflictSubject;
    message?: string;
    /** What the reader can do about it. */
    action?: ReactNode;
};

/** The result of a check for conflicts of interest. */
export function ConflictResults({ report, subject = 'opportunity', message, action }: ResultsProps) {
    const alert = message ?? report.message;
    const [tone, title] = headline(report, subject, alert);
    return (
        <div className="space-y-2 text-sm">
            <Notice tone={tone} title={title} action={action} role={report.unresolved ? 'alert' : 'status'}>
                {report.unresolved && !alert && <p>{text[subject].review}</p>}
                {report.hits.length > 0 && <ConflictPeople hits={report.hits} subject={subject} />}
            </Notice>
            {!report.similar_names_available && !report.message && (
                <p className="text-xs text-foreground-muted">{text.noSimilarity}</p>
            )}
        </div>
    );
}
