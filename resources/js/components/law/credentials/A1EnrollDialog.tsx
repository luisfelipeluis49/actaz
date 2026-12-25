import { useForm } from '@inertiajs/react';
import { type FormEvent, type ReactNode, useRef, useState } from 'react';

import { CONSENT_VERSION, CREDENTIALS_BASE, credentialsText, formatDay } from '../../../i18n/filingCredentials';
import { Button, Dialog, FormField, Input } from '../../ui';
import { Detail, Notice } from '../../deadlines/surface';
import { ConsentCheckbox, optionalText, TextField } from './fields';
import { useUploadCheck } from '../../../lib/useUploadCheck';

const t = credentialsText.enroll;
const f = credentialsText.fields;

export interface InspectedA1Certificate {
    holder_cn: string;
    cpf_masked: string;
    issuer_cn: string | null;
    serial_number: string;
    not_before: string;
    not_after: string;
    fingerprint_sha256: string;
}

type A1Data = {
    label: string;
    oab_masked: string;
    pin: string;
    pfx: File | null;
    consent_accepted: boolean;
};

const EMPTY: A1Data = {
    label: '',
    oab_masked: '',
    pin: '',
    pfx: null,
    consent_accepted: false,
};

function xsrfToken(): string {
    const cookie = document.cookie.split('; ').find((item) => item.startsWith('XSRF-TOKEN='));
    return cookie ? decodeURIComponent(cookie.slice('XSRF-TOKEN='.length)) : '';
}

function a1Payload(data: A1Data, inspected: InspectedA1Certificate | null) {
    const payload: Record<string, string | File> = {
        label: data.label.trim(),
        pin: data.pin,
        consent_accepted: data.consent_accepted ? 'true' : 'false',
        consent_version: CONSENT_VERSION,
    };
    const oab = optionalText(data.oab_masked);
    if (oab) payload.oab_masked = oab;
    if (data.pfx) payload.pfx = data.pfx;
    if (inspected) payload.confirmed_fingerprint = inspected.fingerprint_sha256;
    return payload;
}

function filePinProblem(data: A1Data): [keyof A1Data, string] | null {
    if (!data.pfx) return ['pfx', t.pfxRequired];
    if (!data.pin) return ['pin', t.pinRequired];
    return null;
}

function submitProblem(data: A1Data, inspected: InspectedA1Certificate | null): [keyof A1Data, string] | null {
    if (!data.label.trim()) return ['label', t.labelRequired];
    const secretProblem = filePinProblem(data);
    if (secretProblem) return secretProblem;
    if (!inspected) return ['pfx', t.inspectRequired];
    if (!data.consent_accepted) return ['consent_accepted', t.consentRequired];
    return null;
}

type InspectResponse =
    | { ok: true; data: InspectedA1Certificate }
    | { ok: false; field: 'pfx' | 'pin'; message: string };

async function requestA1Inspection(file: File, pin: string): Promise<InspectResponse> {
    const body = new FormData();
    body.append('pfx', file);
    body.append('pin', pin);
    const response = await fetch(`${CREDENTIALS_BASE}/a1/inspecionar`, {
        method: 'POST',
        headers: {
            Accept: 'application/json',
            'X-Requested-With': 'XMLHttpRequest',
            'X-XSRF-TOKEN': xsrfToken(),
        },
        body,
    });
    const json = (await response.json().catch(() => null)) as
        | (InspectedA1Certificate & { errors?: Record<string, string[]>; message?: string })
        | null;
    if (response.ok && json?.fingerprint_sha256) {
        return { ok: true, data: json };
    }
    if (response.status === 429) return { ok: false, field: 'pfx', message: t.inspectTooMany };
    const pinErr = json?.errors?.pin?.[0];
    if (pinErr) return { ok: false, field: 'pin', message: pinErr };
    const pfxErr = json?.errors?.pfx?.[0] ?? json?.errors?.a1_custody?.[0] ?? json?.message ?? t.inspectError;
    return { ok: false, field: 'pfx', message: pfxErr };
}

function useA1Inspect(
    form: ReturnType<typeof useForm<A1Data>>,
    setInspected: (cert: InspectedA1Certificate | null) => void,
) {
    const [inspecting, setInspecting] = useState(false);
    // Counts readings, so the answer for a file that was since changed or closed is ignored.
    const latest = useRef(0);
    const forget = () => {
        latest.current += 1;
        setInspecting(false);
        setInspected(null);
    };
    const inspect = async () => {
        form.clearErrors('pfx', 'pin');
        const problem = filePinProblem(form.data);
        if (problem) {
            form.setError(problem[0], problem[1]);
            return;
        }
        forget();
        const reading = latest.current;
        setInspecting(true);
        try {
            const result = await requestA1Inspection(form.data.pfx!, form.data.pin);
            if (reading !== latest.current) return;
            if (result.ok) {
                setInspected(result.data);
                return;
            }
            form.setError(result.field, result.message);
        } catch {
            if (reading === latest.current) form.setError('pfx', t.inspectError);
        } finally {
            if (reading === latest.current) setInspecting(false);
        }
    };
    return { inspecting, inspect, forget };
}

function useA1Form(onDone: () => void) {
    const form = useForm<A1Data>(EMPTY);
    const [inspected, setInspected] = useState<InspectedA1Certificate | null>(null);
    const { inspecting, inspect, forget } = useA1Inspect(form, setInspected);

    /** Forgets the password, the file and what was read from it. */
    const clear = () => {
        forget();
        form.reset();
        form.clearErrors();
    };

    form.transform((data) => a1Payload(data, inspected));

    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.clearErrors();
        const problem = submitProblem(form.data, inspected);
        if (problem) {
            form.setError(problem[0], problem[1]);
            return;
        }
        form.post(`${CREDENTIALS_BASE}/a1`, {
            forceFormData: true,
            preserveScroll: true,
            onSuccess: () => {
                clear();
                onDone();
            },
        });
    };

    return { form, inspected, inspecting, inspect, forget, clear, submit };
}

type A1Form = ReturnType<typeof useA1Form>['form'];

function InspectedSummary({ cert }: { cert: InspectedA1Certificate }) {
    return (
        <div className="space-y-3 rounded-lg border border-border bg-surface-muted p-4" data-cred="a1-inspected">
            <p className="text-sm font-medium text-foreground">{t.inspectedTitle}</p>
            <dl className="grid gap-3 sm:grid-cols-2">
                <Detail term={t.inspectedHolder}>{cert.holder_cn}</Detail>
                <Detail term={t.inspectedCpf}>{cert.cpf_masked}</Detail>
                <Detail term={t.inspectedIssuer}>{cert.issuer_cn ?? credentialsText.unknown}</Detail>
                <Detail term={t.inspectedSerial}>{cert.serial_number}</Detail>
                <Detail term={t.inspectedValidity}>
                    {formatDay(cert.not_before)} — {formatDay(cert.not_after)}
                </Detail>
            </dl>
            <p className="text-sm text-foreground-muted">{t.inspectedOwnership}</p>
        </div>
    );
}

function SecretFields({ form, onSecretChange }: { form: A1Form; onSecretChange: () => void }) {
    const check = useUploadCheck('certificate');
    return (
        <>
            <FormField id="cred-pfx" label={f.pfx} hint={f.pfxHint} required error={check.problem ?? form.errors.pfx}>
                <Input
                    name="pfx"
                    type="file"
                    accept=".pfx,.p12"
                    className="py-1.5"
                    onChange={(e) => {
                        onSecretChange();
                        form.setData('pfx', check.take(e.target));
                    }}
                />
            </FormField>
            <TextField
                name="pin"
                type="password"
                autoComplete="off"
                label={f.pin}
                hint={f.pinHint}
                maxLength={128}
                value={form.data.pin}
                onValue={(value) => {
                    onSecretChange();
                    form.setData('pin', value);
                }}
                error={form.errors.pin}
                required
            />
        </>
    );
}

function LabelFields({ form }: { form: A1Form }) {
    return (
        <>
            <TextField
                name="label"
                label={f.label}
                hint={f.labelHint}
                maxLength={160}
                value={form.data.label}
                onValue={(value) => form.setData('label', value)}
                error={form.errors.label}
                required
            />
            <TextField
                name="oab_masked"
                label={f.oabMasked}
                hint={f.oabHint}
                maxLength={32}
                value={form.data.oab_masked}
                onValue={(value) => form.setData('oab_masked', value)}
                error={form.errors.oab_masked}
            />
        </>
    );
}

function A1InspectBlock({
    inspected,
    inspecting,
    processing,
    onInspect,
}: {
    inspected: InspectedA1Certificate | null;
    inspecting: boolean;
    processing: boolean;
    onInspect: () => void;
}) {
    return (
        <>
            <div>
                <Button
                    type="button"
                    variant="secondary"
                    onClick={onInspect}
                    disabled={inspecting || processing}
                    data-cred="a1-inspect-btn"
                >
                    {inspecting ? t.inspectLoading : t.inspectAction}
                </Button>
            </div>
            {inspected && <InspectedSummary cert={inspected} />}
        </>
    );
}

function A1Fields({
    form,
    inspected,
    inspecting,
    onInspect,
    onSecretChange,
}: {
    form: A1Form;
    inspected: InspectedA1Certificate | null;
    inspecting: boolean;
    onInspect: () => void;
    onSecretChange: () => void;
}) {
    return (
        <>
            <Notice tone="warning">{t.a1Description}</Notice>
            <LabelFields form={form} />
            <SecretFields form={form} onSecretChange={onSecretChange} />
            <A1InspectBlock
                inspected={inspected}
                inspecting={inspecting}
                processing={form.processing}
                onInspect={onInspect}
            />
            <ConsentCheckbox
                id="a1-consent"
                name="consent_accepted"
                checked={form.data.consent_accepted}
                onChange={(value) => form.setData('consent_accepted', value)}
                label={t.a1Consent}
                error={form.errors.consent_accepted}
            />
        </>
    );
}

function A1DialogFooter({ onClose, sending, ready }: { onClose: () => void; sending: boolean; ready: boolean }) {
    return (
        <>
            <Button type="button" variant="secondary" onClick={onClose} disabled={sending}>
                {t.cancel}
            </Button>
            <Button type="submit" form="a1-enroll-form" disabled={sending || !ready}>
                {t.submit}
            </Button>
        </>
    );
}

function A1Form({ onSubmit, children }: { onSubmit: (event: FormEvent) => void; children: ReactNode }) {
    return (
        <form
            id="a1-enroll-form"
            onSubmit={onSubmit}
            noValidate
            encType="multipart/form-data"
            autoComplete="off"
            className="space-y-4"
            data-cred="a1-form"
        >
            {children}
        </form>
    );
}

/** "Cadastrar certificado A1": reads holder/CPF/validity from the e-CPF file before storing. */
export default function A1EnrollDialog() {
    const [open, setOpen] = useState(false);
    const { form, inspected, inspecting, inspect, forget, clear, submit } = useA1Form(() => setOpen(false));
    const close = () => {
        setOpen(false);
        clear();
    };
    return (
        <>
            <Button type="button" variant="secondary" onClick={() => setOpen(true)}>
                {t.a1Open}
            </Button>
            <Dialog
                open={open}
                onClose={close}
                title={t.a1Title}
                footer={<A1DialogFooter onClose={close} sending={form.processing} ready={inspected !== null} />}
                closeOnBackdrop={false}
                // The server may already be storing the certificate, so closing now would not cancel anything.
                busy={form.processing}
            >
                <A1Form onSubmit={submit}>
                    <A1Fields
                        form={form}
                        inspected={inspected}
                        inspecting={inspecting}
                        onInspect={() => void inspect()}
                        onSecretChange={forget}
                    />
                </A1Form>
            </Dialog>
        </>
    );
}
