import { Button, buttonClasses, Notice, Section } from '@/components/ui';

import { caseConflictText as text } from '../../../i18n/cases';
import { ConflictClearance } from '../../crm/ConflictClearance';
import { ConflictResults, FrequentParties } from '../../crm/ConflictResults';
import { MarkFrequent } from '../../crm/MarkFrequent';
import type { CaseConflictsModel } from './useCaseConflicts';

/** Stands above the dossier until somebody clears the matches with a reason, or the check runs to its end. */
export function CaseConflictNotice({ status, clientMerged }: Pick<CaseConflictsModel, 'status' | 'clientMerged'>) {
    const state = clientMerged ? 'merged' : status;
    if (state !== 'possible' && state !== 'incomplete' && state !== 'merged') return null;
    const possible = state === 'possible';
    return (
        <Notice
            tone={possible ? 'danger' : 'warning'}
            title={text[state]}
            className="mb-6"
            action={
                <a href="#partes" className={buttonClasses('secondary', 'sm')}>
                    {text.details}
                </a>
            }
        >
            <p>{text[`${state}Help`]}</p>
        </Notice>
    );
}

function savedStatus({ status, clientMerged }: CaseConflictsModel): string {
    if (clientMerged) return text.mergedHelp;
    return status ? text[status] : text.unchecked;
}

/** The last saved result. It has no counts, and it still names the frequent parties of this case. */
function SavedResult({ conflicts, frequent }: { conflicts: CaseConflictsModel; frequent: string[] }) {
    return (
        <div className="space-y-3">
            <p className="text-sm text-foreground-muted">{savedStatus(conflicts)}</p>
            <FrequentParties parties={frequent.map((name) => ({ name, cases: 0 }))} />
        </div>
    );
}

type Props = { conflicts: CaseConflictsModel; canManage: boolean; frequent?: string[] };

/** The check of the client and the opposing party against the records of the office, and its clearance. */
export default function CaseConflicts({ conflicts, canManage, frequent = [] }: Props) {
    const { report, busy, error, clearance } = conflicts;
    const check = canManage && (
        <Button ref={conflicts.checkButton} variant="secondary" size="sm" loading={busy} onClick={conflicts.check}>
            {text.check}
        </Button>
    );
    const release = report?.unresolved && report.can_clear && (
        <ConflictClearance clearance={clearance} snapshot={report.snapshot} disabled={busy} />
    );
    return (
        <Section title={text.title} id="case-conflicts" actions={check || undefined}>
            {error && (
                <Notice tone="danger" role="alert" className="mb-3">
                    {error}
                </Notice>
            )}
            {report ? (
                <ConflictResults
                    report={report}
                    subject="legalCase"
                    action={release || undefined}
                    rowAction={(names) => (
                        <MarkFrequent root={conflicts.root} names={names} onMarked={conflicts.onDecided} />
                    )}
                />
            ) : (
                <SavedResult conflicts={conflicts} frequent={frequent} />
            )}
        </Section>
    );
}
