import { useForm } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import {
    CLOUD_A3_PROVIDERS,
    CONSENT_VERSION,
    CREDENTIALS_BASE,
    credentialsText,
} from '../../../i18n/filingCredentials';
import { Button, Dialog, FormField, Select } from '../../ui';
import { ConsentCheckbox, expiresPayload, optionalText, TextField } from './fields';

const t = credentialsText.enroll;
const f = credentialsText.fields;

type CloudData = {
    provider: string;
    label: string;
    subject_cn: string;
    oab_masked: string;
    issuer_cn: string;
    serial_number: string;
    expires_at: string;
    credential_ref: string;
    consent_accepted: boolean;
};

const EMPTY: CloudData = {
    provider: '',
    label: '',
    subject_cn: '',
    oab_masked: '',
    issuer_cn: '',
    serial_number: '',
    expires_at: '',
    credential_ref: '',
    consent_accepted: false,
};

function cloudPayload(data: CloudData) {
    return {
        provider: data.provider,
        label: data.label.trim(),
        subject_cn: data.subject_cn.trim(),
        oab_masked: optionalText(data.oab_masked),
        issuer_cn: optionalText(data.issuer_cn),
        serial_number: optionalText(data.serial_number),
        expires_at: expiresPayload(data.expires_at),
        credential_ref: data.credential_ref.trim(),
        consent_accepted: data.consent_accepted,
        consent_version: CONSENT_VERSION,
    };
}

/** First client-side problem of the Cloud A3 form, as `[field, message]`, or null when it may be sent. */
function cloudProblem(data: CloudData): [keyof CloudData, string] | null {
    if (!data.provider) return ['provider', t.providerRequired];
    if (!data.label.trim()) return ['label', t.labelRequired];
    if (!data.subject_cn.trim()) return ['subject_cn', t.subjectRequired];
    if (!data.credential_ref.trim()) return ['credential_ref', t.refRequired];
    if (!data.consent_accepted) return ['consent_accepted', t.consentRequired];
    return null;
}

function useCloudForm(onDone: () => void) {
    const form = useForm<CloudData>(EMPTY);
    form.transform(cloudPayload);
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.clearErrors();
        const problem = cloudProblem(form.data);
        if (problem) {
            form.setError(problem[0], problem[1]);
            return;
        }
        form.post(`${CREDENTIALS_BASE}/cloud-a3`, {
            preserveScroll: true,
            onSuccess: () => {
                form.reset();
                onDone();
            },
        });
    };
    return { form, submit };
}

type CloudForm = ReturnType<typeof useCloudForm>['form'];

function IdentityFields({ form }: { form: CloudForm }) {
    const bind = (name: keyof CloudData) => ({
        name,
        value: String(form.data[name]),
        onValue: (value: string) => form.setData(name, value),
        error: form.errors[name],
    });
    return (
        <>
            <FormField id="cred-provider" label={f.provider} required error={form.errors.provider}>
                <Select
                    name="provider"
                    value={form.data.provider}
                    placeholder={f.providerPlaceholder}
                    options={CLOUD_A3_PROVIDERS}
                    onChange={(e) => form.setData('provider', e.target.value)}
                />
            </FormField>
            <TextField {...bind('label')} label={f.label} hint={f.labelHint} maxLength={160} required />
            <TextField {...bind('subject_cn')} label={f.subjectCn} maxLength={255} required />
            <TextField {...bind('oab_masked')} label={f.oabMasked} hint={f.oabHint} maxLength={32} />
            <TextField {...bind('issuer_cn')} label={f.issuerCn} maxLength={255} />
            <TextField {...bind('serial_number')} label={f.serialNumber} maxLength={128} />
            <TextField {...bind('expires_at')} label={f.expiresAt} type="date" />
            <TextField
                {...bind('credential_ref')}
                label={f.credentialRef}
                hint={f.credentialRefHint}
                maxLength={512}
                autoComplete="off"
                required
            />
        </>
    );
}

function CloudFooter({ processing, onClose }: { processing: boolean; onClose: () => void }) {
    return (
        <>
            <Button type="button" variant="secondary" onClick={onClose}>
                {t.cancel}
            </Button>
            <Button type="submit" form="cloud-a3-form" disabled={processing}>
                {t.submit}
            </Button>
        </>
    );
}

/** "Cadastrar A3 em nuvem": the recommended signHash credential, with explicit lawyer consent. */
export default function CloudA3EnrollDialog() {
    const [open, setOpen] = useState(false);
    const { form, submit } = useCloudForm(() => setOpen(false));
    const footer = <CloudFooter processing={form.processing} onClose={() => setOpen(false)} />;
    return (
        <>
            <Button type="button" onClick={() => setOpen(true)}>
                {t.cloudOpen}
            </Button>
            <Dialog
                open={open}
                onClose={() => setOpen(false)}
                title={t.cloudTitle}
                description={t.cloudDescription}
                footer={footer}
                closeOnBackdrop={false}
            >
                <form id="cloud-a3-form" onSubmit={submit} noValidate className="space-y-4" data-cred="cloud-form">
                    <IdentityFields form={form} />
                    <ConsentCheckbox
                        id="cloud-consent"
                        name="consent_accepted"
                        checked={form.data.consent_accepted}
                        onChange={(value) => form.setData('consent_accepted', value)}
                        label={t.cloudConsent}
                        error={form.errors.consent_accepted}
                    />
                </form>
            </Dialog>
        </>
    );
}
