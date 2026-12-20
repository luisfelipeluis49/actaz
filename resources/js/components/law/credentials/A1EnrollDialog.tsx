import { useForm } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { CONSENT_VERSION, CREDENTIALS_BASE, credentialsText, MAX_PFX_BYTES } from '../../../i18n/filingCredentials';
import { Button, Dialog, FormField, Input } from '../../ui';
import { Notice } from '../../deadlines/surface';
import { ConsentCheckbox, expiresPayload, optionalText, TextField } from './fields';

const t = credentialsText.enroll;
const f = credentialsText.fields;

type A1Data = {
    label: string;
    subject_cn: string;
    oab_masked: string;
    expires_at: string;
    pin: string;
    pfx: File | null;
    consent_accepted: boolean;
};

const EMPTY: A1Data = {
    label: '',
    subject_cn: '',
    oab_masked: '',
    expires_at: '',
    pin: '',
    pfx: null,
    consent_accepted: false,
};

/** Multipart fields: strings only (consent as `"true"`), optional fields left out when blank. */
function a1Payload(data: A1Data) {
    const payload: Record<string, string | File> = {
        label: data.label.trim(),
        subject_cn: data.subject_cn.trim(),
        pin: data.pin,
        consent_accepted: data.consent_accepted ? 'true' : 'false',
        consent_version: CONSENT_VERSION,
    };
    const oab = optionalText(data.oab_masked);
    const expires = expiresPayload(data.expires_at);
    if (oab) payload.oab_masked = oab;
    if (expires) payload.expires_at = expires;
    if (data.pfx) payload.pfx = data.pfx;
    return payload;
}

function a1Problem(data: A1Data): [keyof A1Data, string] | null {
    if (!data.label.trim()) return ['label', t.labelRequired];
    if (!data.subject_cn.trim()) return ['subject_cn', t.subjectRequired];
    if (!data.pfx) return ['pfx', t.pfxRequired];
    if (data.pfx.size > MAX_PFX_BYTES) return ['pfx', t.pfxTooLarge];
    if (!data.pin) return ['pin', t.pinRequired];
    if (!data.consent_accepted) return ['consent_accepted', t.consentRequired];
    return null;
}

function useA1Form(onDone: () => void) {
    const form = useForm<A1Data>(EMPTY);
    form.transform(a1Payload);
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.clearErrors();
        const problem = a1Problem(form.data);
        if (problem) {
            form.setError(problem[0], problem[1]);
            return;
        }
        form.post(`${CREDENTIALS_BASE}/a1`, {
            forceFormData: true,
            preserveScroll: true,
            onSuccess: () => {
                form.reset();
                onDone();
            },
        });
    };
    return { form, submit };
}

type A1Form = ReturnType<typeof useA1Form>['form'];

function SecretFields({ form }: { form: A1Form }) {
    return (
        <>
            <FormField id="cred-pfx" label={f.pfx} hint={f.pfxHint} required error={form.errors.pfx}>
                <Input
                    name="pfx"
                    type="file"
                    accept=".pfx,.p12"
                    className="py-1.5"
                    onChange={(e) => form.setData('pfx', e.target.files?.[0] ?? null)}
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
                onValue={(value) => form.setData('pin', value)}
                error={form.errors.pin}
                required
            />
        </>
    );
}

function A1Fields({ form }: { form: A1Form }) {
    const bind = (name: 'label' | 'subject_cn' | 'oab_masked' | 'expires_at') => ({
        name,
        value: form.data[name],
        onValue: (value: string) => form.setData(name, value),
        error: form.errors[name],
    });
    return (
        <>
            <Notice tone="warning">{t.a1Description}</Notice>
            <TextField {...bind('label')} label={f.label} hint={f.labelHint} maxLength={160} required />
            <TextField {...bind('subject_cn')} label={f.subjectCn} maxLength={255} required />
            <TextField {...bind('oab_masked')} label={f.oabMasked} hint={f.oabHint} maxLength={32} />
            <TextField {...bind('expires_at')} label={f.expiresAt} type="date" />
            <SecretFields form={form} />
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

/** "Cadastrar certificado A1": the lawyer's own e-CPF, write-only and purged on revocation. */
export default function A1EnrollDialog() {
    const [open, setOpen] = useState(false);
    const { form, submit } = useA1Form(() => setOpen(false));
    const footer = (
        <>
            <Button type="button" variant="secondary" onClick={() => setOpen(false)}>
                {t.cancel}
            </Button>
            <Button type="submit" form="a1-enroll-form" disabled={form.processing}>
                {t.submit}
            </Button>
        </>
    );
    return (
        <>
            <Button type="button" variant="secondary" onClick={() => setOpen(true)}>
                {t.a1Open}
            </Button>
            <Dialog
                open={open}
                onClose={() => setOpen(false)}
                title={t.a1Title}
                footer={footer}
                closeOnBackdrop={false}
            >
                <form
                    id="a1-enroll-form"
                    onSubmit={submit}
                    noValidate
                    encType="multipart/form-data"
                    autoComplete="off"
                    className="space-y-4"
                    data-cred="a1-form"
                >
                    <A1Fields form={form} />
                </form>
            </Dialog>
        </>
    );
}
