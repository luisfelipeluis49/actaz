import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { unreadableText } from '../../../i18n/unreadable';
import { formatDateTime, filingText as t, toBrasiliaInput } from '../../../i18n/filingPackages';
import { useUploadCheck } from '../../../lib/useUploadCheck';
import { Button, buttonClasses, FormField, Input } from '../../ui';
import { Detail, Notice, SectionCard } from '../../deadlines/surface';
import type { PackageDetail } from './types';
import {
    awaitingDoubleCheck,
    canRecordManualReceipt,
    type FilingAccess,
    isFlaggedProtocolRecovery,
    isReviewer,
    readyForManualReceipt,
} from './workflow';

type ReceiptData = { revision: string; protocol_number: string; filed_at: string; receipt: File | null };

const RECEIPT_ACCEPT = 'application/pdf,image/jpeg,image/png,.pdf,.jpg,.jpeg,.png';

/** The number that the court gave, to start from. Not one to confirm, and not the notice that it cannot be read. */
function knownProtocol(pkg: PackageDetail) {
    const known = !pkg.protocol_unconfirmed && pkg.protocol_number !== unreadableText.placeholder;
    return known ? (pkg.protocol_number ?? '') : '';
}

function useReceiptForm(pkg: PackageDetail) {
    const form = useForm<ReceiptData>({
        revision: String(pkg.revision),
        protocol_number: knownProtocol(pkg),
        filed_at: pkg.protocol_unconfirmed ? '' : toBrasiliaInput(pkg.court_filed_at),
        receipt: null,
    });
    const check = useUploadCheck('proof');
    const submit = (event: FormEvent) => {
        event.preventDefault();
        if (!form.data.receipt) {
            form.setError('receipt', t.receipt.fileRequired);
            return;
        }
        form.transform((data) => ({ ...data, revision: String(pkg.revision) }));
        form.post(`/erp/juridico/peticionamento/${pkg.id}/protocolar`, {
            forceFormData: true,
            preserveScroll: true,
            onHttpException: check.onHttpException,
        });
    };
    return { form, check, submit };
}

type ReceiptForm = ReturnType<typeof useReceiptForm>['form'];

function ProtocolFields({ form, fromCourt }: { form: ReceiptForm; fromCourt: boolean }) {
    return (
        <>
            <FormField
                id="protocol_number"
                label={t.receipt.protocolNumber}
                required
                error={form.errors.protocol_number}
            >
                <Input
                    name="protocol_number"
                    maxLength={120}
                    value={form.data.protocol_number}
                    onChange={(e) => form.setData('protocol_number', e.target.value)}
                />
            </FormField>
            <FormField
                id="filed_at"
                label={t.receipt.filedAt}
                hint={fromCourt ? t.receipt.filedAtCourtHint : t.receipt.filedAtHint}
                error={form.errors.filed_at}
            >
                <Input
                    name="filed_at"
                    type="datetime-local"
                    value={form.data.filed_at}
                    onChange={(e) => form.setData('filed_at', e.target.value)}
                />
            </FormField>
        </>
    );
}

function ReceiptUploadForm({ pkg }: { pkg: PackageDetail }) {
    const { form, check, submit } = useReceiptForm(pkg);
    return (
        <form
            onSubmit={submit}
            noValidate
            encType="multipart/form-data"
            className="space-y-4"
            data-filing="receipt-form"
        >
            <ProtocolFields form={form} fromCourt={Boolean(pkg.court_filed_at) && !pkg.protocol_unconfirmed} />
            <FormField
                id="receipt"
                label={t.receipt.file}
                hint={t.receipt.fileHint}
                required
                error={check.problem ?? form.errors.receipt}
            >
                <Input
                    name="receipt"
                    type="file"
                    accept={RECEIPT_ACCEPT}
                    className="py-1.5"
                    onChange={(e) => form.setData('receipt', check.take(e.target))}
                />
            </FormField>
            <Button type="submit" disabled={form.processing}>
                {t.receipt.submit}
            </Button>
        </form>
    );
}

function FiledRecord({ pkg }: { pkg: PackageDetail }) {
    return (
        <div className="space-y-4" data-filing="filed-record">
            <Notice tone="success">{t.receipt.filedTitle}</Notice>
            <dl className="grid gap-4 sm:grid-cols-3">
                <Detail term={t.receipt.protocolNumber}>
                    <span className="font-mono tabular-nums">{pkg.protocol_number ?? t.unknown}</span>
                </Detail>
                <Detail term={t.receipt.filedAt}>{formatDateTime(pkg.filed_at)}</Detail>
                <Detail term={t.receipt.filedBy}>{pkg.filed_by_name ?? t.unknown}</Detail>
            </dl>
            {pkg.receipt_download_url && (
                <a
                    href={pkg.receipt_download_url}
                    className={buttonClasses('secondary')}
                    data-filing="receipt-download"
                >
                    {t.receipt.download}
                </a>
            )}
        </div>
    );
}

/** Every number the panel does not already show. A second number can mean that the court has the petition twice. */
function numbersToExplain(pkg: PackageDetail): string[] {
    const secondary = pkg.status === 'filed' && pkg.secondary_protocol_number ? [pkg.secondary_protocol_number] : [];
    return [...secondary, ...(pkg.other_court_numbers ?? [])];
}

function OtherNumbersNotice({ numbers, registered }: { numbers: string[]; registered: boolean }) {
    if (numbers.length === 0) return null;
    return (
        <Notice tone="warning" data-filing="other-court-numbers">
            {registered ? t.receipt.otherNumbersNotice(numbers) : t.receipt.discardedNumbersNotice(numbers)}
        </Notice>
    );
}

function Pending({
    pkg,
    access,
    hasReceiptForm,
}: {
    pkg: PackageDetail;
    access: FilingAccess;
    hasReceiptForm: boolean;
}) {
    if (pkg.status !== 'filed' && pkg.protocol_number) {
        return (
            <Notice tone="warning" data-filing="handoff-protocol">
                {pkg.protocol_unconfirmed
                    ? t.receipt.unconfirmedProtocolNotice(
                          pkg.protocol_number,
                          hasReceiptForm,
                          pkg.secondary_protocol_number,
                      )
                    : t.receipt.savedProtocolNotice(pkg.protocol_number, hasReceiptForm, pkg.secondary_protocol_number)}
            </Notice>
        );
    }
    if (awaitingDoubleCheck(pkg)) return <Notice tone="info">{t.receipt.waitingDouble}</Notice>;
    if (readyForManualReceipt(pkg) && isReviewer(pkg, access))
        return <Notice tone="info">{t.receipt.reviewerBlocked}</Notice>;
    return null;
}

function receiptDescription(pkg: PackageDetail, hasReceiptForm: boolean): string | undefined {
    if (pkg.status === 'filed') return undefined;
    if (pkg.status === 'submitting') return t.receipt.submittingDescription;
    if (pkg.status === 'handoff_required' || pkg.handoff_requires_court_check || pkg.case_unresolved_handoff) {
        return hasReceiptForm ? t.receipt.handoffDescription : t.receipt.handoffDescriptionNoForm;
    }
    return hasReceiptForm ? t.receipt.description : t.receipt.descriptionNoForm;
}

/** Assisted filing: records the protocol number and receipt in the Vault (also directly after handoff). */
export default function ReceiptPanel({ pkg, access }: { pkg: PackageDetail; access: FilingAccess }) {
    const otherNumbers = numbersToExplain(pkg);
    if (pkg.status === 'cancelled' && !isFlaggedProtocolRecovery(pkg) && otherNumbers.length === 0) return null;
    const hasReceiptForm = canRecordManualReceipt(pkg, access);
    return (
        <SectionCard
            id="filing-receipt"
            title={t.receipt.title}
            description={receiptDescription(pkg, hasReceiptForm)}
            className="space-y-4"
        >
            <OtherNumbersNotice numbers={otherNumbers} registered={Boolean(pkg.protocol_number)} />
            {pkg.status === 'filed' ? (
                <FiledRecord pkg={pkg} />
            ) : (
                <Pending pkg={pkg} access={access} hasReceiptForm={hasReceiptForm} />
            )}
            {/* The answer to a send can bring the number and its time while the empty form is already on the screen. */}
            {hasReceiptForm && (
                <ReceiptUploadForm key={`${pkg.protocol_number ?? ''}|${pkg.court_filed_at ?? ''}`} pkg={pkg} />
            )}
        </SectionCard>
    );
}
