import { Section } from '@/components/ui';

import { activityLabel, caseFieldLabels, caseStatusLabels, labelFor } from '../../../i18n/cases';
import { countOf, teamText, type WorkKind } from '../../../i18n/team';
import HistoryLine from './HistoryLine';
import LongList from './LongList';

export interface ActivityRow {
    id: number;
    action: string;
    user_name: string | null;
    from_name: string | null;
    to_name: string | null;
    metadata: {
        fields?: string[];
        from?: string;
        to?: string;
        work?: Partial<Record<WorkKind, number>>;
        gives_access?: boolean;
    } & Record<string, unknown>;
    created_at: string;
}

/** "De Usuário removido (3f2a) para Ana Prado: 1 processo, 2 prazos". */
function describeHandOver({ from_name, to_name, metadata: { work, gives_access } }: ActivityRow): string {
    const parts = Object.entries(work ?? {}).map(([kind, count]) => countOf(kind as WorkKind, count));
    const people = `De ${from_name ?? 'Usuário removido'} para ${to_name ?? teamText.nobody.toLowerCase()}`;
    const access = gives_access ? '. Com isso, passou a ver este processo confidencial' : '';
    return `${people}: ${parts.join(', ')}${access}`;
}

function describe(row: ActivityRow): string {
    const { from, to, fields } = row.metadata;
    const { action } = row;
    if (action === 'legal_case.handed_over') return describeHandOver(row);
    if (action === 'legal_case.status_changed' && from && to) {
        return `De ${labelFor(caseStatusLabels, from)} para ${labelFor(caseStatusLabels, to)}`;
    }
    if (action === 'legal_case.updated' && Array.isArray(fields)) {
        return `Campos alterados: ${fields.map((field) => caseFieldLabels[field] ?? field).join(', ')}`;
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
