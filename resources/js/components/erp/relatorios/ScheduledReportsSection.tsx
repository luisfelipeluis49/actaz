import { useState } from 'react';

import { scheduleText } from '../../../i18n/relatorios';
import { Button } from '../../ui';
import { canUseTab, type Member, type ScheduledReport, type ScheduleOutboxFailure } from './schedule-format';
import { ScheduleCard } from './ScheduleCard';
import { ScheduleFormDialog } from './ScheduleFormDialog';
import { ScheduleOutboxFailures } from './ScheduleOutboxFailures';

export interface ScheduledReportsProps {
    canManage: boolean;
    schedules: ScheduledReport[];
    failures: ScheduleOutboxFailure[];
    tabs: string[];
    members: Member[];
    /** The viewer's permission keys (`auth.permissions`), used to hide tabs the server would refuse. */
    permissions: readonly string[];
}

/** Which dialog is open: none, the create form, or the edit form of one schedule. */
type Editing = { schedule: ScheduledReport | null } | null;

/** Whether the section has anything to show for this viewer. */
export function hasScheduleContent(canManage: boolean, schedules: unknown[] = [], failures: unknown[] = []): boolean {
    return canManage || schedules.length > 0 || failures.length > 0;
}

function SectionHeader({ canManage, onCreate }: { canManage: boolean; onCreate: () => void }) {
    return (
        <div className="flex flex-wrap items-start justify-between gap-3">
            <div className="flex min-w-0 flex-col gap-1">
                <h2 id="agendamentos-titulo" className="font-serif text-xl leading-tight text-foreground">
                    {scheduleText.sectionTitle}
                </h2>
                <p className="max-w-prose text-sm text-foreground-muted">{scheduleText.sectionIntro}</p>
            </div>
            {canManage && (
                <Button type="button" onClick={onCreate}>
                    {scheduleText.create}
                </Button>
            )}
        </div>
    );
}

/** "Entregas agendadas por e-mail" (#222): schedules, their recent runs and recent delivery failures. */
export function ScheduledReportsSection(props: ScheduledReportsProps) {
    const { canManage, schedules, failures, tabs, members, permissions } = props;
    const [editing, setEditing] = useState<Editing>(null);
    const formTabs = tabs.filter((tab) => canUseTab(tab, permissions) || tab === editing?.schedule?.report_tab);
    return (
        <section aria-labelledby="agendamentos-titulo" className="space-y-4" data-schedule="section">
            <SectionHeader canManage={canManage} onCreate={() => setEditing({ schedule: null })} />
            {schedules.length === 0 ? (
                <p className="rounded-card border border-border bg-surface px-4 py-3 text-sm text-foreground-muted">
                    {scheduleText.empty}
                </p>
            ) : (
                <ul className="flex flex-col gap-4">
                    {schedules.map((schedule) => (
                        <li key={schedule.id}>
                            <ScheduleCard
                                schedule={schedule}
                                members={members}
                                canManage={canManage && canUseTab(schedule.report_tab, permissions)}
                                onEdit={(item) => setEditing({ schedule: item })}
                            />
                        </li>
                    ))}
                </ul>
            )}
            <ScheduleOutboxFailures failures={failures} />
            {canManage && editing && (
                <ScheduleFormDialog
                    schedule={editing.schedule}
                    tabs={formTabs}
                    members={members}
                    onClose={() => setEditing(null)}
                />
            )}
        </section>
    );
}
