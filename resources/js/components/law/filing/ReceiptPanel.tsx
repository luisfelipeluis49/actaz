import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { formatDateTime, filingText as t } from '../../../i18n/filingPackages';
import { Button, buttonClasses, FormField, Input } from '../../ui';
import { Detail, Notice, SectionCard } from '../../deadlines/surface';
import type { PackageDetail } from './types';
import {
    awaitingDoubleCheck,
    canRecordManualReceipt,
    type FilingAccess,
    isReviewer,
    isTerminal,
    readyForManualReceipt,
} from './workflow';

type ReceiptData = { revision: string; protocol_number: string; filed_at: string; receipt: File | null };

const RECEIPT_ACCEPT = 'application/pdf,image/jpeg,image/png,.pdf,.jpg,.jpeg,.png';
const MAX_RECEIPT_BYTES = 5 * 1024 * 1024;

function useReceiptForm(pkg: PackageDetail) {
    const form = useForm<ReceiptData>({
        revision: String(pkg.revision),
        protocol_number: pkg.protocol_number ?? '',
        filed_at: '',
        receipt: null,
    });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        if (!form.data.receipt) {
            form.setError('receipt', t.receipt.fileRequired);
            return;
        }
        if (form.data.receipt.size > MAX_RECEIPT_BYTES) {
            form.setError('receipt', t.receipt.fileTooLarge);
            return;
        }
        form.transform((data) => ({ ...data, revision: String(pkg.revision) }));
        form.post(`/erp/juridico/peticionamento/${pkg.id}/protocolar`, { forceFormData: true, preserveScroll: true });
    };
    return { form, submit };
}

type ReceiptForm = ReturnType<typeof useReceiptForm>['form'];

function ProtocolFields({ form }: { form: ReceiptForm }) {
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
                hint={t.receipt.filedAtHint}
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
    const { form, submit } = useReceiptForm(pkg);
    return (
        <form
            onSubmit={submit}
            noValidate
            encType="multipart/form-data"
            className="space-y-4"
            data-filing="receipt-form"
        >
            <ProtocolFields form={form} />
            <FormField
                id="receipt"
                label={t.receipt.file}
                hint={t.receipt.fileHint}
                required
                error={form.errors.receipt}
            >
                <Input
                    name="receipt"
                    type="file"
                    accept={RECEIPT_ACCEPT}
                    className="py-1.5"
                    onChange={(e) => form.setData('receipt', e.target.files?.[0] ?? null)}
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

function Pending({ pkg, access }: { pkg: PackageDetail; access: FilingAccess }) {
    if (!isTerminal(pkg.status) && pkg.protocol_number) {
        return (
            <Notice tone="warning" data-filing="handoff-protocol">
                {t.receipt.savedProtocolNotice(pkg.protocol_number)}
            </Notice>
        );
    }
    if (awaitingDoubleCheck(pkg)) return <Notice tone="info">{t.receipt.waitingDouble}</Notice>;
    if (readyForManualReceipt(pkg) && isReviewer(pkg, access))
        return <Notice tone="info">{t.receipt.reviewerBlocked}</Notice>;
    return null;
}

function receiptDescription(pkg: PackageDetail): string | undefined {
    if (pkg.status === 'filed') return undefined;
    if (pkg.status === 'submitting') return t.receipt.submittingDescription;
    if (pkg.status === 'handoff_required' || pkg.handoff_requires_court_check || pkg.case_unresolved_handoff) {
        return t.receipt.handoffDescription;
    }
    return t.receipt.description;
}

/** Assisted filing: records the protocol number and receipt in the Vault (also directly after handoff). */
export default function ReceiptPanel({ pkg, access }: { pkg: PackageDetail; access: FilingAccess }) {
    if (pkg.status === 'cancelled') return null;
    return (
        <SectionCard
            id="filing-receipt"
            title={t.receipt.title}
            description={receiptDescription(pkg)}
            className="space-y-4"
        >
            {pkg.status === 'filed' ? <FiledRecord pkg={pkg} /> : <Pending pkg={pkg} access={access} />}
            {canRecordManualReceipt(pkg, access) && <ReceiptUploadForm pkg={pkg} />}
        </SectionCard>
    );
}
