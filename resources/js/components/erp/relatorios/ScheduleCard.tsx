import { type ReactNode, useId } from 'react';

import { formatDateTimeBR } from '../../../i18n/notifications';
import { scheduleText } from '../../../i18n/relatorios';
import { Badge, Card } from '../../ui';
import { sanitizeError } from '../../notifications/OutboxFailuresCard';
import { tabLabel } from './format';
import { cadenceSummary, type Member, periodSummary, type ScheduledReport } from './schedule-format';
import { ManagerActions, RecipientActions } from './ScheduleActions';
import { RecipientList, RunHistory } from './ScheduleRuns';

function Detail({ term, children }: { term: string; children: ReactNode }) {
    return (
        <div className="flex min-w-0 flex-col gap-0.5">
            <dt className="text-xs font-medium text-foreground-muted">{term}</dt>
            <dd className="text-sm break-words text-foreground">{children}</dd>
        </div>
    );
}

function ScheduleDetails({ schedule, members }: { schedule: ScheduledReport; members: Member[] }) {
    const paused = schedule.paused_at !== null;
    const responsible = members.find((member) => member.id === schedule.responsible_user_id);
    return (
        <dl className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
            <Detail term={scheduleText.cadenceLabel}>{cadenceSummary(schedule)}</Detail>
            <Detail term={scheduleText.periodLabel}>{periodSummary(schedule.period_months)}</Detail>
            <Detail term={scheduleText.nextRun}>
                {paused ? scheduleText.pausedNext : formatDateTimeBR(schedule.next_run_at)}
            </Detail>
            <Detail term={scheduleText.lastRun}>
                {schedule.last_run_at ? formatDateTimeBR(schedule.last_run_at) : scheduleText.never}
            </Detail>
            {responsible && <Detail term={scheduleText.responsibleLabel}>{responsible.name}</Detail>}
            {schedule.last_error && (
                <Detail term={scheduleText.lastErrorLabel}>{sanitizeError(schedule.last_error)}</Detail>
            )}
        </dl>
    );
}

function ScheduleHeader({ schedule, headingId }: { schedule: ScheduledReport; headingId: string }) {
    const paused = schedule.paused_at !== null;
    return (
        <header className="flex flex-wrap items-start justify-between gap-2">
            <h3 id={headingId} className="min-w-0 font-serif text-xl leading-tight break-words text-foreground">
                {schedule.name}
            </h3>
            <div className="flex flex-wrap gap-1.5">
                <Badge tone="gold">
                    <span className="sr-only">{scheduleText.tabLabel}: </span>
                    {tabLabel(schedule.report_tab)}
                </Badge>
                <Badge tone={paused ? 'warning' : 'success'} dot>
                    {paused ? scheduleText.statusPaused : scheduleText.statusActive}
                </Badge>
            </div>
        </header>
    );
}

function SelfStatus({ schedule }: { schedule: ScheduledReport }) {
    if (!schedule.is_current_user_recipient) return null;
    return (
        <p className="text-sm text-foreground-muted">
            {schedule.current_user_unsubscribed ? scheduleText.youAreUnsubscribed : scheduleText.youAreSubscribed}
        </p>
    );
}

interface CardProps {
    schedule: ScheduledReport;
    members: Member[];
    canManage: boolean;
    onEdit: (schedule: ScheduledReport) => void;
}

/** One schedule on a solid card: summary, recipients, recent runs and the allowed actions. */
export function ScheduleCard({ schedule, members, canManage, onEdit }: CardProps) {
    const headingId = `agendamento-${useId()}`;
    return (
        <Card
            as="article"
            aria-labelledby={headingId}
            data-schedule-id={schedule.id}
            className="flex flex-col gap-4 p-4"
        >
            <ScheduleHeader schedule={schedule} headingId={headingId} />
            <ScheduleDetails schedule={schedule} members={members} />
            <div className="flex flex-col gap-1.5">
                <h4 className="text-xs font-medium text-foreground-muted">{scheduleText.recipientsLabel}</h4>
                <RecipientList recipients={schedule.recipients} />
                <SelfStatus schedule={schedule} />
            </div>
            <RunHistory name={schedule.name} runs={schedule.recent_runs} />
            <div className="flex flex-wrap gap-2">
                {canManage && (
                    <ManagerActions schedule={schedule} describedBy={headingId} onEdit={() => onEdit(schedule)} />
                )}
                <RecipientActions schedule={schedule} describedBy={headingId} />
            </div>
        </Card>
    );
}
