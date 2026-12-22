import { dayMonth } from '../../i18n/inicio';
import { stagnationStrings } from '../../i18n/stagnation';
import type { StagnationAlertRow } from '../stagnation/types';
import { Badge, Section, SectionLink } from '../ui';
import { HomeRow } from './HomeRow';

const text = stagnationStrings.widget;

export type StagnationSummary = { open_count: number; top: StagnationAlertRow[] };

const reasonOf = ({ kind }: StagnationAlertRow) =>
    kind === 'threshold' ? null : (stagnationStrings.kinds[kind] ?? kind);

/** The user's cases without movement for too long, the longest first (#31). Only while there are any. */
export function HomeStalled({ summary }: { summary: StagnationSummary }) {
    if (summary.open_count === 0) return null;
    return (
        <Section
            title={text.title}
            description={text.count(summary.open_count)}
            actions={<SectionLink href="/erp/juridico/processos-parados">{text.seeAll}</SectionLink>}
        >
            <ul className="divide-y divide-border">
                {summary.top.map((alert) => (
                    <HomeRow
                        key={alert.id}
                        href={`/erp/juridico/cases/${alert.legal_case_id}`}
                        title={alert.case_title}
                        detail={[reasonOf(alert), `Última movimentação em ${dayMonth(alert.last_movement_on)}`]
                            .filter(Boolean)
                            .join(' · ')}
                        badge={<Badge tone="warning">{stagnationStrings.daysValue(alert.days_without_movement)}</Badge>}
                    />
                ))}
            </ul>
        </Section>
    );
}
