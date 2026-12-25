import { Section } from '@/components/ui';

import { historyLevelLabels } from '../../../i18n/case-access';
import { activityLabel, caseFieldLabels, caseStatusLabels, labelFor } from '../../../i18n/cases';
import { countOf, type WorkKind } from '../../../i18n/team';
import HistoryLine from './HistoryLine';
import LongList from './LongList';

export interface ActivityRow {
    id: number;
    action: string;
    user_name: string | null;
    /** Who was added, removed or made responsible, and who was responsible before. */
    person_name: string | null;
    previous_name: string | null;
    /** The rest of the metadata depends on the action; `from` and `to` are ids when the responsible lawyer changed. */
    metadata: {
        fields?: string[];
        from?: string | number | null;
        to?: string | number | null;
        reason?: string | null;
        /** The work that a removed member left, by kind. */
        work?: Partial<Record<WorkKind, number>>;
        /** A confidential case opened for the new responsible lawyer when a member was removed. */
        gives_access?: boolean;
    };
    created_at: string;
}

const NOBODY = 'ninguém';

function change(labels: Record<string, string>, { from, to, reason }: ActivityRow['metadata']): string {
    if (!from || !to) return '';
    const levels = `De ${labelFor(labels, String(from))} para ${labelFor(labels, String(to))}`;
    return reason ? `${levels}. Motivo: ${reason}` : levels;
}

/** "De Usuário removido (3f2a) para Ana Prado: 2 prazos". */
function describeWork(people: string, work: ActivityRow['metadata']['work']): string {
    const parts = Object.entries(work ?? {}).map(([kind, count]) => countOf(kind as WorkKind, count));
    return `${people}: ${parts.join(', ')}`;
}

function describe({ action, metadata, person_name: person, previous_name: previous }: ActivityRow): string {
    if (action === 'legal_case.status_changed') return change(caseStatusLabels, metadata);
    if (action === 'legal_case.confidentiality_changed') return change(historyLevelLabels, metadata);
    const people = `De ${previous ?? NOBODY} para ${person ?? NOBODY}`;
    if (action === 'legal_case.responsible_changed') {
        return metadata.gives_access ? `${people}. Com isso, passou a ver este processo confidencial` : people;
    }
    if (action === 'legal_case.handed_over') return describeWork(people, metadata.work);
    if (action === 'legal_case.member_added' || action === 'legal_case.member_removed') return person ?? '';
    if (action === 'legal_case.updated' && Array.isArray(metadata.fields)) {
        return `Campos alterados: ${metadata.fields.map((field) => caseFieldLabels[field] ?? field).join(', ')}`;
    }
    return '';
}

/** What the firm did in this case, the latest first. */
export default function CaseActivity({ activity }: { activity: ActivityRow[] }) {
    return (
        <Section title="Histórico do escritório" id="case-activity">
            {activity.length === 0 ? (
                <p className="text-sm text-foreground-muted">Nenhuma atividade registrada.</p>
            ) : (
                <LongList as="ol" items={activity}>
                    {(row) => (
                        <HistoryLine
                            key={row.id}
                            title={activityLabel(row.action)}
                            detail={describe(row)}
                            at={row.created_at}
                            by={row.user_name}
                        />
                    )}
                </LongList>
            )}
        </Section>
    );
}
