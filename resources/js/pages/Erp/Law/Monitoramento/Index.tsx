import { Head, Link, router, useForm, usePage } from '@inertiajs/react';
import type { FormEvent } from 'react';

import type { MonitorView } from '../../../../components/law/CaseMovements';
import { Notice } from '../../../../components/law/tools/Notice';
import { Lively } from '../../../../components/motion';
import { Badge, Button, buttonClasses, Card, FormField, Select, useConfirm } from '../../../../components/ui';
import { processMonitoringPtBR as t } from '../../../../i18n/process-monitoring';
import ErpLayout from '../../../../layouts/ErpLayout';

interface MonitorRow extends MonitorView {
    case_label: string;
    is_sealed: boolean;
    sealed_monitoring_opted_in: boolean;
}

interface Candidate {
    id: number;
    label: string;
    is_sealed: boolean;
    sealed_monitoring_opted_in: boolean;
}

interface Props {
    firm: { id: number; name: string };
    monitors: MonitorRow[];
    candidates: Candidate[];
    configured: boolean;
}

const isOptedInSealed = (row: { is_sealed: boolean; sealed_monitoring_opted_in: boolean }) =>
    row.is_sealed && row.sealed_monitoring_opted_in;

function candidateLabel(candidate: Candidate): string {
    return isOptedInSealed(candidate) ? `${candidate.label} — ${t.sealedBadge}` : candidate.label;
}

function OptedInBadge() {
    return (
        <Badge tone="warning" data-sealed-monitoring="badge">
            {t.sealedBadge}
        </Badge>
    );
}

function SealedCandidates({ candidates }: { candidates: Candidate[] }) {
    const sealed = candidates.filter(isOptedInSealed);
    if (sealed.length === 0) {
        return null;
    }
    return (
        <ul aria-label={t.sealedBadge} className="mt-3 flex flex-wrap gap-2 text-xs text-foreground-muted">
            {sealed.map((candidate) => (
                <li key={candidate.id} className="flex items-center gap-2">
                    <span>{candidate.label}</span>
                    <OptedInBadge />
                </li>
            ))}
        </ul>
    );
}

function PageNotices() {
    const { status, errors } = usePage<{
        status?: string;
        errors?: Record<string, string>;
    }>().props;
    return (
        <>
            {typeof status === 'string' && (
                <Notice tone="success" role="status" className="mb-4">
                    {status}
                </Notice>
            )}
            {errors && Object.keys(errors).length > 0 && (
                <Notice tone="danger" role="alert" className="mb-4">
                    {Object.values(errors).join(' ')}
                </Notice>
            )}
        </>
    );
}

function EnableForm({ candidates }: { candidates: Props['candidates'] }) {
    const form = useForm({ legal_case_id: '' });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post('/erp/juridico/monitoramento', {
            preserveScroll: true,
            onSuccess: () => form.reset(),
        });
    };
    return (
        <form onSubmit={submit} className="flex flex-wrap items-end gap-3">
            <FormField
                id="monitor-case"
                label={t.enable.case}
                error={form.errors.legal_case_id}
                className="min-w-64 flex-1"
            >
                <Select
                    value={form.data.legal_case_id}
                    onChange={(event) => form.setData('legal_case_id', event.target.value)}
                    required
                    placeholder={t.enable.choose}
                    options={candidates.map((option) => ({
                        value: String(option.id),
                        label: candidateLabel(option),
                    }))}
                />
            </FormField>
            <Button type="submit" disabled={form.processing}>
                {t.enable.submit}
            </Button>
        </form>
    );
}

function DisableButton({ monitor }: { monitor: MonitorRow }) {
    const confirm = useConfirm();
    const disable = async () => {
        const question = {
            title: t.list.confirmDisable,
            description: t.list.confirmDisableDetail,
            confirmLabel: t.list.disable,
            tone: 'danger' as const,
        };
        if (!(await confirm(question))) return;
        router.post(
            `/erp/juridico/monitoramento/${monitor.id}/desativar`,
            { revision: String(monitor.revision) },
            { preserveScroll: true },
        );
    };
    return (
        <Button size="sm" variant="secondary" className="text-danger" onClick={disable}>
            {t.list.disable}
        </Button>
    );
}

function MonitorSummary({ monitor }: { monitor: MonitorRow }) {
    return (
        <div className="min-w-0 flex-1">
            <div className="flex flex-wrap items-center gap-2">
                <span className="font-medium text-foreground">{monitor.case_label}</span>
                {isOptedInSealed(monitor) && <OptedInBadge />}
                <Badge tone={monitor.active ? 'success' : 'neutral'}>
                    {monitor.active ? t.list.active : t.list.inactive}
                </Badge>
                {monitor.new_count > 0 && (
                    <Badge tone="info">
                        {t.list.newMovements}: {monitor.new_count}
                    </Badge>
                )}
            </div>
            <div className="mt-1 text-xs text-foreground-muted">
                {t.list.court} {monitor.tribunal} · {t.list.lastChecked}: {monitor.last_checked_at ?? t.list.never}
            </div>
            {monitor.last_error && (
                <p role="alert" className="mt-1 text-xs text-danger">
                    {monitor.last_error}
                    {monitor.consecutive_failures > 1 && ` (${monitor.consecutive_failures} ${t.list.failures})`}
                </p>
            )}
        </div>
    );
}

function MonitorItem({ monitor }: { monitor: MonitorRow }) {
    return (
        <li className="flex flex-wrap items-start justify-between gap-3 px-4 py-3">
            <MonitorSummary monitor={monitor} />
            <div className="flex gap-2">
                <Link
                    href={`/erp/juridico/cases/${monitor.legal_case_id}#andamentos`}
                    className={buttonClasses('secondary', 'sm')}
                >
                    {t.list.open}
                </Link>
                {monitor.active && <DisableButton monitor={monitor} />}
            </div>
        </li>
    );
}

function MonitorList({ monitors }: { monitors: MonitorRow[] }) {
    return (
        <Card as="section" aria-labelledby="monitor-list-title" className="overflow-hidden">
            <h2
                id="monitor-list-title"
                className="border-b border-border px-4 py-3 text-base font-semibold text-foreground"
            >
                {t.list.title}
            </h2>
            {monitors.length === 0 ? (
                <p className="px-4 py-6 text-sm text-foreground-muted">{t.list.empty}</p>
            ) : (
                <Lively as="ul" className="divide-y divide-border">
                    {monitors.map((monitor) => (
                        <MonitorItem key={monitor.id} monitor={monitor} />
                    ))}
                </Lively>
            )}
            <p className="border-t border-border px-4 py-2 text-xs text-foreground-muted">{t.list.hidden}</p>
        </Card>
    );
}

function EnableCard({ candidates }: { candidates: Candidate[] }) {
    return (
        <Card as="section" aria-labelledby="monitor-enable-title" className="mb-6 p-4">
            <h2 id="monitor-enable-title" className="mb-3 text-base font-semibold text-foreground">
                {t.enable.title}
            </h2>
            {candidates.length === 0 ? (
                <p className="text-sm text-foreground-muted">{t.enable.none}</p>
            ) : (
                <>
                    <EnableForm candidates={candidates} />
                    <SealedCandidates candidates={candidates} />
                </>
            )}
            <p className="mt-3 text-xs text-foreground-muted">{t.sealedNote}</p>
        </Card>
    );
}

export default function MonitoramentoIndex({ firm, monitors, candidates, configured }: Props) {
    return (
        <ErpLayout firmName={firm.name} title={t.pageTitle} description={t.intro}>
            <Head title={`${t.pageTitle} — ActaZ`} />
            <PageNotices />
            {!configured && (
                <Notice tone="warning" className="mb-4">
                    {t.notConfigured}
                </Notice>
            )}
            {configured && <EnableCard candidates={candidates} />}
            <MonitorList monitors={monitors} />
        </ErpLayout>
    );
}
