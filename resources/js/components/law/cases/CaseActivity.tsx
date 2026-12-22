import { Section } from '@/components/ui';

import { activityLabels, caseFieldLabels, caseStatusLabels, labelFor } from '../../../i18n/cases';
import HistoryLine from './HistoryLine';
import LongList from './LongList';

export interface ActivityRow {
    id: number;
    action: string;
    user_name: string | null;
    metadata: { fields?: string[]; from?: string; to?: string } & Record<string, unknown>;
    created_at: string;
}

function describe({ action, metadata: { from, to, fields } }: ActivityRow): string {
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
                            title={activityLabels[row.action] ?? row.action}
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
