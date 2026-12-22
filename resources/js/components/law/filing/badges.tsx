import { courtSystemLabel, filingText as t, statusLabel, statusTone } from '../../../i18n/filingPackages';
import { Badge } from '../../ui';

export function FilingStatusBadge({ status, label }: { status: string; label?: string }) {
    return (
        <Badge tone={statusTone(status)} dot data-filing-status={status}>
            {statusLabel(status, label)}
        </Badge>
    );
}

export function PreflightBadge({ passed }: { passed: boolean }) {
    return (
        <Badge tone={passed ? 'success' : 'neutral'} data-preflight={passed ? 'passed' : 'pending'}>
            {passed ? t.table.preflightOk : t.table.preflightPending}
        </Badge>
    );
}

export function DoubleCheckBadge({ required, done }: { required: boolean; done: boolean }) {
    if (!required) {
        return <span className="text-sm text-foreground-muted">{t.table.doubleNotRequired}</span>;
    }
    return (
        <Badge tone={done ? 'success' : 'warning'} data-double-check={done ? 'done' : 'pending'}>
            {done ? t.table.doubleDone : t.table.doublePending}
        </Badge>
    );
}

export function CourtBadge({ label, code, system }: { label: string; code: string; system: string }) {
    return (
        <span className="inline-flex flex-wrap items-center gap-1.5">
            <Badge tone="info">{label}</Badge>
            {code && <span className="font-mono text-xs text-foreground-muted tabular-nums">{code}</span>}
            {system && <span className="sr-only">{courtSystemLabel(system)}</span>}
        </span>
    );
}
