import { useState } from 'react';

import { Badge, Button } from '@/components/ui';

import { processMonitoringPtBR } from '../../i18n/process-monitoring';
import { AuthorizeDialog, RevokeDialog } from './SealedMonitoringDialogs';

const t = processMonitoringPtBR.sealed;

/** `process_monitoring.sealed_monitoring`, built by the backend for #204 (ADR 0073). */
export interface SealedMonitoringView {
    is_sealed: boolean;
    opted_in: boolean;
    opted_in_at: string | null;
    opted_in_by_name: string | null;
    reason: string | null;
    revoked_at: string | null;
    can_manage_opt_in: boolean;
    case_revision: number;
}

type Open = 'autorizar' | 'revogar' | null;

function AuditDetails({ sealed }: { sealed: SealedMonitoringView }) {
    return (
        <dl className="mt-3 grid gap-x-4 gap-y-1 text-sm sm:grid-cols-[max-content_1fr]">
            {sealed.opted_in_by_name && (
                <>
                    <dt className="text-foreground-muted">{t.authorizedBy}</dt>
                    <dd className="text-foreground">{sealed.opted_in_by_name}</dd>
                </>
            )}
            {sealed.opted_in_at && (
                <>
                    <dt className="text-foreground-muted">{t.authorizedAt}</dt>
                    <dd className="text-foreground tabular-nums">{sealed.opted_in_at}</dd>
                </>
            )}
            {sealed.reason && (
                <>
                    <dt className="text-foreground-muted">{t.reason}</dt>
                    <dd className="whitespace-pre-line text-foreground">{sealed.reason}</dd>
                </>
            )}
        </dl>
    );
}

function NotAuthorizedDetails({ sealed, onOpen }: { sealed: SealedMonitoringView; onOpen: (open: Open) => void }) {
    return (
        <>
            {sealed.revoked_at && (
                <p className="mt-2 text-sm text-foreground-muted">
                    {t.revokedAt} <span className="tabular-nums">{sealed.revoked_at}</span>
                </p>
            )}
            {sealed.can_manage_opt_in ? (
                <Button className="mt-3" variant="secondary" onClick={() => onOpen('autorizar')}>
                    {t.authorize}
                </Button>
            ) : (
                <p role="note" data-sealed-monitoring="admin-only" className="mt-3 text-sm text-foreground">
                    {t.adminOnly}
                </p>
            )}
        </>
    );
}

function AuthorizedDetails({ sealed, onOpen }: { sealed: SealedMonitoringView; onOpen: (open: Open) => void }) {
    return (
        <>
            <AuditDetails sealed={sealed} />
            {sealed.can_manage_opt_in && (
                <Button className="mt-3 text-danger" variant="secondary" onClick={() => onOpen('revogar')}>
                    {t.revoke}
                </Button>
            )}
        </>
    );
}

/**
 * Sealed-case (Art. 189 CPC) opt-in status inside "Andamentos" (#204). Only the CNJ number ever reaches the
 * aggregator, and only after a firm Administrator authorizes it on this dossier.
 */
export default function SealedMonitoringPanel({ caseId, sealed }: { caseId: number; sealed: SealedMonitoringView }) {
    const [open, setOpen] = useState<Open>(null);
    const close = () => setOpen(null);
    return (
        <section
            aria-labelledby="sealed-monitoring-title"
            data-sealed-monitoring="panel"
            className="mb-4 rounded-control border border-warning/40 bg-warning-subtle p-4"
        >
            <div className="flex flex-wrap items-center justify-between gap-2">
                <h3 id="sealed-monitoring-title" className="text-sm font-semibold text-foreground">
                    {t.title}
                </h3>
                <Badge tone={sealed.opted_in ? 'info' : 'warning'}>
                    {sealed.opted_in ? t.authorized : t.notAuthorized}
                </Badge>
            </div>
            <p className="mt-2 text-sm text-foreground">{t.explanation}</p>
            {sealed.opted_in ? (
                <AuthorizedDetails sealed={sealed} onOpen={setOpen} />
            ) : (
                <NotAuthorizedDetails sealed={sealed} onOpen={setOpen} />
            )}
            {open === 'autorizar' && (
                <AuthorizeDialog caseId={caseId} revision={sealed.case_revision} onClose={close} />
            )}
            {open === 'revogar' && <RevokeDialog caseId={caseId} revision={sealed.case_revision} onClose={close} />}
        </section>
    );
}
