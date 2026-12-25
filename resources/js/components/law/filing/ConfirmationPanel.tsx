import { Link, router, useForm } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { FILING_BASE, formatDateTime, shortSha, filingText as t } from '../../../i18n/filingPackages';
import { Button } from '../../ui';
import { choiceClass, Detail, InlineError, linkClass, Notice, SectionCard } from '../../deadlines/surface';
import type { PackageDetail } from './types';
import {
    awaitingDoubleCheck,
    canApproveDoubleCheck,
    canConfirm,
    canRecordManualReceipt,
    type FilingAccess,
    isConfirmer,
    isTerminal,
} from './workflow';

function Checkbox({
    id,
    checked,
    disabled,
    onChange,
    label,
    error,
}: {
    id: string;
    checked: boolean;
    disabled?: boolean;
    onChange: (value: boolean) => void;
    label: string;
    error?: string;
}) {
    return (
        <div>
            <div className="flex items-start gap-2">
                <input
                    id={id}
                    name={id}
                    type="checkbox"
                    checked={checked}
                    disabled={disabled}
                    onChange={(e) => onChange(e.target.checked)}
                    aria-invalid={error ? true : undefined}
                    aria-describedby={error ? `${id}-error` : undefined}
                    className={`${choiceClass} mt-0.5`}
                />
                <label htmlFor={id} className="text-sm text-foreground">
                    {label}
                </label>
            </div>
            <InlineError id={`${id}-error`} error={error} role="alert" />
        </div>
    );
}

function useConfirmForm(pkg: PackageDetail) {
    const form = useForm({ acknowledge_content: false, double_check_required: pkg.double_check_required });
    form.transform(
        (data) =>
            ({
                revision: pkg.revision,
                acknowledge_content: data.acknowledge_content,
                double_check_required: pkg.double_check_required || data.double_check_required,
            }) as unknown as typeof data,
    );
    const submit = (event: FormEvent) => {
        event.preventDefault();
        if (!form.data.acknowledge_content) {
            form.setError('acknowledge_content', t.ackRequired);
            return;
        }
        form.post(`/erp/juridico/peticionamento/${pkg.id}/confirmar`, { preserveScroll: true });
    };
    return { form, submit };
}

function ConfirmForm({ pkg }: { pkg: PackageDetail }) {
    const { form, submit } = useConfirmForm(pkg);
    const locked = pkg.double_check_required;
    return (
        <form onSubmit={submit} noValidate className="space-y-4" data-filing="confirm-form">
            <Checkbox
                id="acknowledge_content"
                checked={form.data.acknowledge_content}
                onChange={(v) => form.setData('acknowledge_content', v)}
                label={t.confirmation.acknowledge}
                error={form.errors.acknowledge_content}
            />
            <Checkbox
                id="double_check_required"
                checked={locked || form.data.double_check_required}
                disabled={locked}
                onChange={(v) => form.setData('double_check_required', v)}
                label={t.confirmation.requireDouble}
            />
            {locked && <p className="text-sm text-foreground-muted">{t.confirmation.requireDoubleLocked}</p>}
            <Button type="submit" disabled={form.processing}>
                {t.confirmation.submit}
            </Button>
        </form>
    );
}

function TargetSummary({ pkg }: { pkg: PackageDetail }) {
    return (
        <dl className="grid gap-4 sm:grid-cols-2" data-filing="confirmation-target">
            <Detail term={t.confirmation.targetCourt}>
                {pkg.court_label} ({pkg.court_code})
            </Detail>
            <Detail term={t.confirmation.targetInstance}>{pkg.case_instance_label ?? t.unknown}</Detail>
        </dl>
    );
}

function ConfirmationRecord({ pkg }: { pkg: PackageDetail }) {
    return (
        <dl className="grid gap-4 sm:grid-cols-3" data-filing="confirmation-record">
            <Detail term={t.confirmation.confirmedBy}>{pkg.confirmed_by_name ?? t.unknown}</Detail>
            <Detail term={t.confirmation.confirmedAt}>{formatDateTime(pkg.confirmed_at)}</Detail>
            <Detail term={t.confirmation.manifest}>
                <span className="font-mono text-xs" title={pkg.confirmation_sha256 ?? undefined}>
                    {shortSha(pkg.confirmation_sha256)}
                </span>
            </Detail>
        </dl>
    );
}

function DoubleCheckBlock({ pkg, access }: { pkg: PackageDetail; access: FilingAccess }) {
    const [processing, setProcessing] = useState(false);
    const approve = () => {
        if (processing) return;
        setProcessing(true);
        router.post(
            `/erp/juridico/peticionamento/${pkg.id}/conferencia`,
            { revision: pkg.revision },
            { preserveScroll: true, onFinish: () => setProcessing(false) },
        );
    };
    if (pkg.double_checked_at) {
        return (
            <dl className="grid gap-4 sm:grid-cols-2" data-filing="double-check-record">
                <Detail term={t.doubleCheck.doneBy}>{pkg.double_checked_by_name ?? t.unknown}</Detail>
                <Detail term={t.doubleCheck.doneAt}>{formatDateTime(pkg.double_checked_at)}</Detail>
            </dl>
        );
    }
    if (canApproveDoubleCheck(pkg, access)) {
        return (
            <Button type="button" onClick={approve} disabled={processing}>
                {t.doubleCheck.approve}
            </Button>
        );
    }
    const message = isConfirmer(pkg, access) ? t.doubleCheck.selfBlocked : t.doubleCheck.waiting;
    return (
        <Notice tone="info" data-filing="double-check-blocked">
            {message}
        </Notice>
    );
}

function DoubleCheckSection({ pkg, access }: { pkg: PackageDetail; access: FilingAccess }) {
    return (
        <section
            aria-labelledby="filing-double-title"
            className="space-y-3 border-t border-border pt-4"
            data-filing="double-check"
        >
            <h3 id="filing-double-title" className="font-serif text-lg text-foreground">
                {t.doubleCheck.title}
            </h3>
            <p className="text-sm text-foreground-muted">{t.doubleCheck.description}</p>
            <DoubleCheckBlock pkg={pkg} access={access} />
        </section>
    );
}

function CourtCheckRecord({ pkg }: { pkg: PackageDetail }) {
    return (
        <dl className="grid gap-4 sm:grid-cols-2" data-filing="court-check-record">
            <Detail term={t.confirmation.courtCheckedBy}>{pkg.court_checked_by_name ?? t.unknown}</Detail>
            <Detail term={t.confirmation.courtCheckedAt}>{formatDateTime(pkg.court_checked_at)}</Detail>
            {pkg.court_check_reason && (
                <Detail term={t.confirmation.courtCheckReason} wide>
                    <span className="whitespace-pre-wrap">{pkg.court_check_reason}</span>
                </Detail>
            )}
        </dl>
    );
}

function Guidance({ pkg, hasReceiptForm }: { pkg: PackageDetail; hasReceiptForm: boolean }) {
    if (!isTerminal(pkg.status) && pkg.case_unresolved_handoff) {
        return (
            <Notice tone="warning" data-filing="case-unresolved-handoff">
                {t.confirmation.caseUnresolvedHandoff}{' '}
                <Link href={`${FILING_BASE}/${pkg.case_unresolved_handoff.package_id}`} className={linkClass}>
                    {t.confirmation.openUnresolvedPackage}
                </Link>
            </Notice>
        );
    }
    if (pkg.status === 'handoff_required') {
        return <Notice tone="warning">{hasReceiptForm ? t.confirmation.handoff : t.confirmation.handoffNoForm}</Notice>;
    }
    if (!pkg.preflight_passed && !isTerminal(pkg.status))
        return <Notice tone="neutral">{t.confirmation.needsPreflight}</Notice>;
    return null;
}

/** Human confirmation (AGENTS.md §5.6) and the two-person double check (ADR 0015). */
export default function ConfirmationPanel({ pkg, access }: { pkg: PackageDetail; access: FilingAccess }) {
    const showDouble = pkg.double_check_required && (awaitingDoubleCheck(pkg) || Boolean(pkg.double_checked_at));
    const allowConfirm = canConfirm(pkg, access) && !pkg.case_unresolved_handoff;
    const hasReceiptForm = canRecordManualReceipt(pkg, access);
    return (
        <SectionCard
            id="filing-confirmation"
            title={t.confirmation.title}
            description={t.confirmation.description}
            className="space-y-4"
        >
            <TargetSummary pkg={pkg} />
            <Guidance pkg={pkg} hasReceiptForm={hasReceiptForm} />
            {pkg.confirmed_at && <ConfirmationRecord pkg={pkg} />}
            {pkg.court_checked_at && <CourtCheckRecord pkg={pkg} />}
            {allowConfirm && <ConfirmForm pkg={pkg} />}
            {showDouble && <DoubleCheckSection pkg={pkg} access={access} />}
        </SectionCard>
    );
}
