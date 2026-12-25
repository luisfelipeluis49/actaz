import type { ReactNode } from 'react';

import { conflictText as text } from '../../i18n/crm';
import { frequentText } from '../../i18n/frequentParties';
import { Notice, type NoticeTone } from '../ui';
import { ConflictPeople, type ConflictSubject, type RowAction } from './ConflictPeople';
import type { Report } from './useConflictEditor';

export interface ConflictBlock extends Report {
    message: string;
}

/** The report the server sends with a 409 when it refuses to win an opportunity. */
export function readConflictBlock(data: unknown): ConflictBlock | null {
    if (typeof data !== 'object' || !data || !('hits' in data) || !Array.isArray(data.hits)) return null;
    return data as ConflictBlock;
}

/** What to do about matches that nobody cleared. Only some readers may clear them. */
function advice({ can_clear }: Report, subject: ConflictSubject): string {
    return can_clear ? text[subject].review : text[subject].ask;
}

/** What the check left out, so that "no match" is not read as "nothing there". */
function NotCompared({ report, subject }: { report: Report; subject: ConflictSubject }) {
    if (!report.unreadable_record && !report.unnamed_party) return null;
    return (
        <Notice tone="warning" role="status">
            {report.unreadable_record && (
                <p>
                    {text.unreadableRecord} {subject === 'opportunity' && text.opportunity.unreadable}
                </p>
            )}
            {report.unnamed_party && <p>{text.unnamedParty}</p>}
        </Notice>
    );
}

function headline(report: Report, subject: ConflictSubject, alert: string | null | undefined): [NoticeTone, string] {
    if (report.unresolved) return ['danger', alert || text.possible];
    if (alert) return [report.unreadable_record ? 'warning' : 'neutral', alert];
    const isPartial = report.unreadable_record || report.unnamed_party;
    if (!report.hits.length) return isPartial ? ['warning', text.noHitsCompared] : ['success', text.noHits];
    return report.unreadable_record ? ['warning', text.releasedCompared] : ['success', text[subject].released];
}

/** A check is never silent about a party that it did not warn about. */
export function FrequentParties({ parties }: { parties: NonNullable<Report['frequent']> }) {
    if (parties.length === 0) return null;
    return (
        <Notice tone="info" role="status">
            {parties.map((party) => (
                <p key={party.name} className="[overflow-wrap:anywhere]">
                    {frequentText.note(party.name, party.cases)}
                </p>
            ))}
        </Notice>
    );
}

type ResultsProps = {
    report: Report;
    subject?: ConflictSubject;
    message?: string;
    /** What the reader can do about it. */
    action?: ReactNode;
    rowAction?: RowAction;
};

/** The result of a check for conflicts of interest. */
export function ConflictResults({ report, subject = 'opportunity', message, action, rowAction }: ResultsProps) {
    const alert = message ?? report.message;
    const [tone, title] = headline(report, subject, alert);
    return (
        <div className="space-y-2 text-sm">
            <Notice tone={tone} title={title} action={action} role={report.unresolved ? 'alert' : 'status'}>
                {report.unresolved && !alert && <p>{advice(report, subject)}</p>}
                {report.hits.length > 0 && <ConflictPeople hits={report.hits} subject={subject} action={rowAction} />}
            </Notice>
            <FrequentParties parties={report.frequent ?? []} />
            <NotCompared report={report} subject={subject} />
            {!report.similar_names_available && !report.message && (
                <p className="text-xs text-foreground-muted">{text.noSimilarity}</p>
            )}
        </div>
    );
}
