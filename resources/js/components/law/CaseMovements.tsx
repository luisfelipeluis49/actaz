import { Link, router, usePage } from '@inertiajs/react';

import { Pop, Swap } from '@/components/motion';
import { Badge, Button, buttonClasses, cn, DateBlock, Menu, Notice, Section } from '@/components/ui';

import { movementStatusLabel, processMonitoringPtBR as t } from '../../i18n/process-monitoring';
import { newDeadlinePath } from './cases/CaseHeader';
import LongList from './cases/LongList';
import SealedMonitoringPanel, { type SealedMonitoringView } from './SealedMonitoringPanel';

export interface MovementView {
    id: number;
    occurred_at: string;
    code: string | null;
    description: string;
    status: string;
    revision: number;
}

export interface MonitorView {
    id: number;
    legal_case_id: number;
    tribunal: string;
    provider: string;
    active: boolean;
    last_checked_at: string | null;
    last_error: string | null;
    consecutive_failures: number;
    revision: number;
    new_count: number;
}

/** The `process_monitoring` prop built by `law::process_monitoring::dossier_section` (#70). */
export interface ProcessMonitoringSection {
    configured: boolean;
    monitor: MonitorView | null;
    movements: MovementView[];
    can_handle: boolean;
    can_manage: boolean;
    sealed_monitoring?: SealedMonitoringView;
}

type Act = (movement: MovementView, action: 'leitura' | 'triagem') => void;

/** `21/12/2026 14:30`, as the server writes it, back to the day a `DateBlock` draws. */
const isoDay = (moment: string) => moment.slice(0, 10).split('/').reverse().join('-');

type ActionProps = { caseId: number; movement: MovementView; act: Act };

function MovementActions({ caseId, movement, act }: ActionProps) {
    return (
        <>
            <Button variant="secondary" size="sm" onClick={() => act(movement, 'triagem')}>
                {t.section.triage}
            </Button>
            <Menu
                label={`Ações do andamento de ${movement.occurred_at}`}
                items={[
                    movement.status === 'nova' && {
                        label: t.section.markRead,
                        onSelect: () => act(movement, 'leitura'),
                    },
                    { label: t.section.registerDeadline, href: newDeadlinePath(caseId) },
                ]}
            />
        </>
    );
}

function MovementItem({ canHandle, ...action }: ActionProps & { canHandle: boolean }) {
    const { movement } = action;
    const { occurred_at, code, description, status } = movement;
    const isNew = status === 'nova';
    return (
        <li className="flex flex-wrap items-start gap-x-3.5 gap-y-2 py-3.5">
            <span aria-hidden="true">
                <DateBlock date={isoDay(occurred_at)} />
            </span>
            <div className="min-w-0 flex-1 basis-72">
                <p
                    className={cn(
                        'max-w-[75ch] text-sm leading-relaxed whitespace-pre-line text-foreground',
                        isNew && 'font-semibold',
                    )}
                >
                    {description}
                </p>
                <p className="mt-0.5 text-xs text-foreground-muted tabular-nums">
                    {[occurred_at, code && `código ${code}`].filter(Boolean).join(' · ')}
                </p>
            </div>
            <div className="flex min-h-8 shrink-0 items-center gap-2">
                <Badge tone={isNew ? 'info' : 'neutral'} dot={isNew}>
                    <Swap value={status}>{movementStatusLabel(status)}</Swap>
                </Badge>
                {canHandle && status !== 'triada' && <MovementActions {...action} />}
            </div>
        </li>
    );
}

function MonitorStatus({ monitor }: { monitor: MonitorView }) {
    return (
        <>
            <p className="text-xs text-foreground-muted tabular-nums">
                {t.section.lastChecked}: {monitor.last_checked_at ?? t.list.never}
                {!monitor.active && ` · ${t.section.inactive}`}
            </p>
            {monitor.last_error && (
                <Notice tone="danger" role="alert" className="mt-3">
                    {monitor.last_error}
                </Notice>
            )}
        </>
    );
}

function Title({ monitor }: { monitor: MonitorView | null }) {
    const count = monitor?.new_count ?? 0;
    return (
        <span className="inline-flex items-center gap-2">
            {t.section.title}
            {count > 0 && (
                <Pop>
                    <Badge tone="info">
                        <Swap value={count}>
                            {count} {count === 1 ? 'nova' : 'novas'}
                        </Swap>
                    </Badge>
                </Pop>
            )}
        </span>
    );
}

/** Why no movement is on the screen, in the order a person can do something about it. */
function nothingYet({ configured, monitor }: ProcessMonitoringSection): string {
    if (!configured) return t.section.notConfigured;
    return monitor ? t.section.empty : t.section.notEnabled;
}

/** Marks a movement as read or decided. The revision keeps two people from deciding over each other. */
function useAct(caseId: number): Act {
    return (movement, action) =>
        router.post(
            `/erp/juridico/cases/${caseId}/andamentos/${movement.id}/${action}`,
            { revision: String(movement.revision) },
            { preserveScroll: true },
        );
}

function Movements({ caseId, section }: { caseId: number; section: ProcessMonitoringSection }) {
    const act = useAct(caseId);
    const { movements, can_handle } = section;
    if (movements.length === 0) return <p className="text-sm text-foreground-muted">{nothingYet(section)}</p>;
    return (
        <>
            <LongList items={movements} className="divide-y divide-border">
                {(movement) => (
                    <MovementItem
                        key={movement.id}
                        caseId={caseId}
                        movement={movement}
                        canHandle={can_handle}
                        act={act}
                    />
                )}
            </LongList>
            <p className="mt-3 text-xs text-foreground-muted">
                {t.section.triageHint} {t.section.baseline}
            </p>
        </>
    );
}

/**
 * Court movements on the case dossier (#70, ADR 0073). Reads the `process_monitoring` page prop itself, so
 * `Cases/Show.tsx` only needs one import and one render line.
 */
export default function CaseMovements({ caseId }: { caseId: number }) {
    const section = usePage<{ process_monitoring?: ProcessMonitoringSection }>().props.process_monitoring;
    if (!section) {
        return null;
    }
    const { monitor, can_manage, sealed_monitoring } = section;
    return (
        <Section
            title={<Title monitor={monitor} />}
            id="case-movements-title"
            description={monitor && <MonitorStatus monitor={monitor} />}
            actions={
                can_manage && (
                    <Link href="/erp/juridico/monitoramento" className={buttonClasses('secondary', 'sm')}>
                        {t.section.manage}
                    </Link>
                )
            }
        >
            {sealed_monitoring?.is_sealed && <SealedMonitoringPanel caseId={caseId} sealed={sealed_monitoring} />}
            <Movements caseId={caseId} section={section} />
        </Section>
    );
}
