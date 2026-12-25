import { router, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { invoicingText as text } from '../../../i18n/invoicing';
import { useUploadCheck } from '../../../lib/useUploadCheck';
import { Badge, Button, FormField, Input } from '../../ui';
import { type FirmCertificateSummary, formatCnpj } from './invoicing-types';

const checkbox = 'ax-focus-ring size-5 accent-primary';
const t = text.nfse;

export function FormErrorsList({ errors }: { errors: Partial<Record<string, string>> }) {
    const msgs = Object.values(errors).filter((v): v is string => Boolean(v));
    if (msgs.length === 0) {
        return null;
    }
    return (
        <div role="alert">
            <ul className="list-disc pl-5 text-xs text-danger-emphasis">
                {msgs.map((msg) => (
                    <li key={msg}>{msg}</li>
                ))}
            </ul>
        </div>
    );
}

function CertOptInForm({ enabled }: { enabled: boolean }) {
    const form = useForm({ enabled, acknowledged: false });
    function submit(event: FormEvent) {
        event.preventDefault();
        form.post('/erp/financeiro/faturamento/nfse/certificado/opt-in', {
            preserveScroll: true,
            preserveState: 'errors',
        });
    }
    return (
        <form className="grid gap-3 rounded-control border border-border bg-surface-subtle p-4" onSubmit={submit}>
            <label className="flex items-center gap-3 text-sm text-foreground">
                <input
                    className={checkbox}
                    type="checkbox"
                    checked={form.data.enabled}
                    onChange={(event) => form.setData('enabled', event.target.checked)}
                />
                {t.certOptInCheck}
            </label>
            {form.data.enabled && (
                <label className="flex items-center gap-3 text-sm text-foreground-muted">
                    <input
                        className={checkbox}
                        type="checkbox"
                        checked={form.data.acknowledged}
                        onChange={(event) => form.setData('acknowledged', event.target.checked)}
                    />
                    {t.certOptInAck}
                </label>
            )}
            <FormErrorsList errors={form.errors} />
            <Button type="submit" variant="secondary" className="justify-self-start" disabled={form.processing}>
                {t.saveCertOptIn}
            </Button>
        </form>
    );
}

function useCertUploadForm() {
    return useForm({
        label: '',
        pfx: null as File | null,
        pin: '',
        consent_accepted: false,
        consent_version: 'v1',
    });
}

type CertUpload = ReturnType<typeof useCertUploadForm>;

type CertCheck = ReturnType<typeof useUploadCheck>;

function CertUploadFields({ form, check }: { form: CertUpload; check: CertCheck }) {
    return (
        <>
            <FormField label={t.certLabel} error={form.errors.label}>
                <Input required value={form.data.label} onChange={(e) => form.setData('label', e.target.value)} />
            </FormField>
            <FormField label={t.certPin} error={form.errors.pin}>
                <Input
                    required
                    type="password"
                    autoComplete="new-password"
                    value={form.data.pin}
                    onChange={(e) => form.setData('pin', e.target.value)}
                />
            </FormField>
            <div className="sm:col-span-2">
                <FormField label={t.certFile} error={check.problem ?? form.errors.pfx}>
                    <Input
                        required
                        className="py-1.5"
                        type="file"
                        accept=".pfx,.p12,application/x-pkcs12"
                        onChange={(e) => form.setData('pfx', check.take(e.target))}
                    />
                </FormField>
            </div>
        </>
    );
}

function CertUploadForm() {
    const form = useCertUploadForm();
    const check = useUploadCheck('certificate');
    function submit(event: FormEvent) {
        event.preventDefault();
        form.post('/erp/financeiro/faturamento/nfse/certificado', {
            forceFormData: true,
            preserveScroll: true,
            preserveState: 'errors',
            onHttpException: check.onHttpException,
            onSuccess: () => form.reset('pin', 'pfx'),
        });
    }
    return (
        <form className="grid gap-3 sm:grid-cols-2" encType="multipart/form-data" onSubmit={submit}>
            <CertUploadFields form={form} check={check} />
            <label className="flex items-center gap-3 text-sm text-foreground sm:col-span-2">
                <input
                    className={checkbox}
                    type="checkbox"
                    checked={form.data.consent_accepted}
                    onChange={(e) => form.setData('consent_accepted', e.target.checked)}
                />
                {t.certConsent}
            </label>
            <div className="sm:col-span-2">
                <FormErrorsList errors={form.errors} />
            </div>
            <Button type="submit" variant="secondary" className="justify-self-start" disabled={form.processing}>
                {t.uploadCert}
            </Button>
        </form>
    );
}

function CertStatus({ cert }: { cert: FirmCertificateSummary }) {
    const revoke = () =>
        router.delete(`/erp/financeiro/faturamento/nfse/certificado/${cert.id}`, { preserveScroll: true });
    return (
        <div className="flex items-center gap-2">
            <Badge tone={cert.status === 'active' ? 'success' : 'neutral'}>
                {t.certStatuses[cert.status] ?? cert.status}
            </Badge>
            {cert.status === 'active' && (
                <Button type="button" variant="danger" onClick={revoke}>
                    {t.revokeCert}
                </Button>
            )}
        </div>
    );
}

function CertList({ certificates }: { certificates: FirmCertificateSummary[] }) {
    if (certificates.length === 0) {
        return <p className="text-sm text-foreground-muted">{t.noCerts}</p>;
    }
    return (
        <ul className="grid gap-2">
            {certificates.map((cert) => (
                <li
                    key={cert.id}
                    className="flex flex-wrap items-center justify-between gap-3 rounded-control border border-border p-3 text-sm"
                >
                    <div>
                        <p className="font-medium text-foreground">
                            {cert.label} · CNPJ {formatCnpj(cert.cnpj)}
                        </p>
                        <p className="text-xs text-foreground-muted">
                            {cert.subject_cn} · Validade: {cert.expires_at.slice(0, 10)}
                        </p>
                    </div>
                    <CertStatus cert={cert} />
                </li>
            ))}
        </ul>
    );
}

export function NfseCertCustodySection({
    certCustodyEnabled,
    certificates,
}: {
    certCustodyEnabled: boolean;
    certificates: FirmCertificateSummary[];
}) {
    return (
        <div className="grid gap-3 border-t border-border pt-4">
            <h3 className="text-base font-semibold text-foreground">{t.certTitle}</h3>
            <p className="text-sm text-foreground-muted">{t.certNote}</p>
            <CertOptInForm enabled={certCustodyEnabled} />
            {certCustodyEnabled && <CertUploadForm />}
            <CertList certificates={certificates} />
        </div>
    );
}
