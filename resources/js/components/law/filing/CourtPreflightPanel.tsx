import { Link, router } from '@inertiajs/react';

import {
    courtSystemLabel,
    formatBytes,
    formatCivilDate,
    filingText as t,
    mimeLabel,
} from '../../../i18n/filingPackages';
import { Badge, Button } from '../../ui';
import { courtArticles } from '../../deadlines/courtArticles';
import { Detail, linkClass, Notice, SectionCard } from '../../deadlines/surface';
import { CourtBadge } from './badges';
import type { CourtProfile, LinkedDeadline, PackageDetail, PreflightItem } from './types';

const mimes = (list: string[]) => list.map(mimeLabel).join(', ');

function CourtDetails({ pkg, profile }: { pkg: PackageDetail; profile: CourtProfile }) {
    return (
        <dl className="grid gap-4 sm:grid-cols-2">
            <Detail term={t.court.identified}>
                <CourtBadge
                    label={pkg.court_label || profile.court_label}
                    code={pkg.court_code}
                    system={pkg.court_system}
                />
            </Detail>
            <Detail term={t.court.system}>{courtSystemLabel(pkg.court_system || profile.court_system)}</Detail>
            <Detail term={t.court.cnj}>
                <span className="font-mono tabular-nums">{pkg.cnj_number}</span>
            </Detail>
            <Detail term={t.court.kind}>{pkg.petition_kind_label}</Detail>
            <Detail term={t.court.maxFile}>{formatBytes(profile.max_single_file_bytes)}</Detail>
            <Detail term={t.court.maxTotal}>{formatBytes(profile.max_total_bytes)}</Detail>
            <Detail term={t.court.petitionMimes}>{mimes(profile.accepted_petition_mimes)}</Detail>
            <Detail term={t.court.attachmentMimes}>{mimes(profile.accepted_attachment_mimes)}</Detail>
        </dl>
    );
}

function DeadlineContext({ deadline, court }: { deadline: LinkedDeadline | null; court: string }) {
    return (
        <div className="rounded-control border border-border bg-surface-subtle p-4" data-filing="deadline">
            <h3 className="text-sm font-semibold text-foreground">{t.court.deadline}</h3>
            {deadline ? (
                <>
                    <p className="mt-1 text-sm text-foreground">
                        <Link href={`/erp/juridico/prazos/${deadline.id}`} className={linkClass}>
                            {deadline.title}
                        </Link>{' '}
                        <Badge tone={deadline.cancelled ? 'danger' : 'neutral'}>{deadline.workflow_label}</Badge>
                    </p>
                    <p className="mt-1 text-sm text-foreground">
                        {t.court.fatal}: <strong>{formatCivilDate(deadline.fatal_deadline)}</strong> · {t.court.soft}:{' '}
                        {formatCivilDate(deadline.soft_deadline)}
                    </p>
                    <p className="mt-1 text-xs text-foreground-muted">
                        {deadline.cancelled
                            ? t.court.deadlineCancelled
                            : t.court.deadlineNote(courtArticles(court)?.businessDays)}
                    </p>
                </>
            ) : (
                <p className="mt-1 text-sm text-foreground-muted">{t.court.noDeadline}</p>
            )}
        </div>
    );
}

function ChecklistItem({ item }: { item: PreflightItem }) {
    return (
        <li data-check={item.code} data-passed={item.passed} className="flex items-start gap-3">
            <Badge tone={item.passed ? 'success' : item.required ? 'danger' : 'warning'}>
                {item.passed ? t.court.itemOk : t.court.itemFail}
            </Badge>
            <span className="text-sm text-foreground">
                <span className="font-medium">{item.label}</span>
                {!item.required && <span className="text-foreground-muted"> ({t.court.optional})</span>}
                {item.detail && <span className="block text-foreground-muted">{item.detail}</span>}
            </span>
        </li>
    );
}

function Checklist({ pkg }: { pkg: PackageDetail }) {
    const report = pkg.preflight_report;
    const items = report?.items ?? [];
    if (items.length === 0) {
        return <p className="text-sm text-foreground-muted">{t.court.notRun}</p>;
    }
    return (
        <>
            <Notice tone={pkg.preflight_passed ? 'success' : 'warning'} className="mb-3">
                {pkg.preflight_passed ? t.court.passed : t.court.failed}
                {report?.attachment_count !== undefined &&
                    ` ${t.court.totals(report.attachment_count, formatBytes(report.total_bytes ?? 0))}`}
            </Notice>
            <ul className="space-y-3" data-filing="checklist">
                {items.map((item) => (
                    <ChecklistItem key={item.code} item={item} />
                ))}
            </ul>
        </>
    );
}

type PanelProps = { pkg: PackageDetail; profile: CourtProfile; deadline: LinkedDeadline | null; editable: boolean };

/** Court profile, linked deadline (display only) and the deterministic pre-flight checklist. */
export default function CourtPreflightPanel({ pkg, profile, deadline, editable }: PanelProps) {
    const run = () => router.post(`/erp/juridico/peticionamento/${pkg.id}/pre-check`, {}, { preserveScroll: true });
    const hasConfirmation = Boolean(pkg.confirmed_at);
    return (
        <SectionCard id="filing-court" title={t.court.title} className="space-y-5">
            <CourtDetails pkg={pkg} profile={profile} />
            {profile.guidance.length > 0 && (
                <div>
                    <h3 className="text-sm font-semibold text-foreground">{t.court.guidance}</h3>
                    <ul className="mt-1 list-disc space-y-1 pl-5 text-sm text-foreground-muted">
                        {profile.guidance.map((line) => (
                            <li key={line}>{line}</li>
                        ))}
                    </ul>
                </div>
            )}
            <DeadlineContext deadline={deadline} court={pkg.court_code} />
            <div>
                <h3 className="mb-2 text-sm font-semibold text-foreground">{t.court.checklist}</h3>
                <Checklist pkg={pkg} />
            </div>
            {editable && (
                <div className="flex flex-wrap items-center gap-3">
                    <Button type="button" variant="secondary" onClick={run}>
                        {t.court.run}
                    </Button>
                    {hasConfirmation && <p className="text-sm text-foreground-muted">{t.court.rerunHint}</p>}
                </div>
            )}
        </SectionCard>
    );
}
