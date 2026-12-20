import { Link, router, usePage } from '@inertiajs/react';

import { Badge, Button, Card, buttonClasses } from '@/components/ui';

import { movementStatusLabel, processMonitoringPtBR as t } from '../../i18n/process-monitoring';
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

function MovementActions({ movement, act }: { movement: MovementView; act: Act }) {
    return (
        <div className="mt-2 flex flex-wrap items-center gap-2">
            {movement.status === 'nova' && (
                <Button variant="secondary" size="sm" onClick={() => act(movement, 'leitura')}>
                    {t.section.markRead}
                </Button>
            )}
            <Button variant="secondary" size="sm" onClick={() => act(movement, 'triagem')}>
                {t.section.triage}
            </Button>
            <Link href="/erp/juridico/prazos/novo" className={buttonClasses('secondary', 'sm')}>
                {t.section.registerDeadline}
            </Link>
        </div>
    );
}

function MovementItem({ movement, canHandle, act }: { movement: MovementView; canHandle: boolean; act: Act }) {
    return (
        <li className="py-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
                <span className="text-sm font-medium text-foreground tabular-nums">
                    {movement.occurred_at}
                    {movement.code && <span className="ml-2 font-normal text-foreground-muted">{movement.code}</span>}
                </span>
                <Badge tone={movement.status === 'nova' ? 'info' : 'neutral'}>
                    {movementStatusLabel(movement.status)}
                </Badge>
            </div>
            <p className="mt-1 text-sm whitespace-pre-line text-foreground">{movement.description}</p>
            {canHandle && movement.status !== 'triada' && <MovementActions movement={movement} act={act} />}
        </li>
    );
}

function MonitorStatus({ monitor }: { monitor: MonitorView }) {
    return (
        <div className="mb-4 space-y-1 text-xs text-foreground-muted">
            <p>
                {t.section.lastChecked}: {monitor.last_checked_at ?? t.list.never}
                {!monitor.active && ` · ${t.section.inactive}`}
            </p>
            {monitor.last_error && (
                <p role="alert" className="text-danger">
                    {monitor.last_error}
                </p>
            )}
        </div>
    );
}

function MovementsHeader({ monitor, canManage }: { monitor: MonitorView | null; canManage: boolean }) {
    return (
        <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
            <h2 id="case-movements-title" className="font-serif text-xl text-foreground">
                {t.section.title}
                {monitor && monitor.new_count > 0 && (
                    <Badge tone="info" className="ml-2 align-middle font-sans">
                        {monitor.new_count} {monitor.new_count === 1 ? 'nova' : 'novas'}
                    </Badge>
                )}
            </h2>
            {canManage && (
                <Link href="/erp/juridico/monitoramento" className={buttonClasses('secondary')}>
                    {t.section.manage}
                </Link>
            )}
        </div>
    );
}

function MovementList({ movements, canHandle, act }: { movements: MovementView[]; canHandle: boolean; act: Act }) {
    return (
        <>
            <ul className="divide-y divide-border">
                {movements.map((movement) => (
                    <MovementItem key={movement.id} movement={movement} canHandle={canHandle} act={act} />
                ))}
            </ul>
            <p className="mt-3 text-xs text-foreground-muted">
                {t.section.triageHint} {t.section.baseline}
            </p>
        </>
    );
}

/**
 * Court movements on the case dossier (#70, ADR 0073). Reads the `process_monitoring` page prop itself, so
 * `Cases/Show.tsx` only needs one import and one render line. The page has no tabs; this is its "Andamentos" section.
 */
export default function CaseMovements({ caseId }: { caseId: number }) {
    const section = usePage<{ process_monitoring?: ProcessMonitoringSection }>().props.process_monitoring;
    if (!section) {
        return null;
    }
    const { monitor, movements, can_handle, can_manage, configured } = section;

    const act: Act = (movement, action) => {
        router.post(
            `/erp/juridico/cases/${caseId}/andamentos/${movement.id}/${action}`,
            { revision: String(movement.revision) },
            { preserveScroll: true },
        );
    };

    return (
        <Card as="section" id={t.section.anchor} aria-labelledby="case-movements-title" className="p-6">
            <MovementsHeader monitor={monitor} canManage={can_manage} />
            {section.sealed_monitoring?.is_sealed && (
                <SealedMonitoringPanel caseId={caseId} sealed={section.sealed_monitoring} />
            )}
            {!configured && <p className="text-sm text-warning-emphasis">{t.section.notConfigured}</p>}
            {configured && !monitor && <p className="text-sm text-foreground-muted">{t.section.notEnabled}</p>}
            {monitor && <MonitorStatus monitor={monitor} />}
            {monitor && movements.length === 0 && <p className="text-sm text-foreground-muted">{t.section.empty}</p>}
            {movements.length > 0 && <MovementList movements={movements} canHandle={can_handle} act={act} />}
        </Card>
    );
}
