import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { CREDENTIALS_BASE, credentialsText } from '../../../i18n/filingCredentials';
import { Badge, Button, FormField, Select } from '../../ui';
import { Notice, SectionCard } from '../../deadlines/surface';
import type { CredentialView } from './types';

const t = credentialsText.homologation;

export interface HomologationCourtView {
    court_code: string;
    court_name: string;
    instance: string;
    enabled: boolean;
}

interface Props {
    enabled: boolean;
    courts: HomologationCourtView[];
    ownActiveA1: CredentialView[];
}

function useHomologationForm(courts: HomologationCourtView[], ownActiveA1: CredentialView[]) {
    const first = courts[0];
    const form = useForm({
        target: `${first.court_code}|${first.instance}`,
        credential_id: String(ownActiveA1[0].id),
    });
    form.transform((data) => {
        const [court_code, instance] = data.target.split('|');
        return { court_code, instance, credential_id: Number(data.credential_id) };
    });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(`${CREDENTIALS_BASE}/homologacao`, { preserveScroll: true });
    };
    return { form, submit };
}

function HomologationForm({ courts, ownActiveA1 }: { courts: HomologationCourtView[]; ownActiveA1: CredentialView[] }) {
    const { form, submit } = useHomologationForm(courts, ownActiveA1);
    return (
        <form onSubmit={submit} noValidate className="space-y-4" data-cred="homologation-form">
            <FormField id="homologation-court" label={t.court} required error={form.errors.target}>
                <Select
                    name="target"
                    value={form.data.target}
                    options={courts.map((c) => ({
                        value: `${c.court_code}|${c.instance}`,
                        label: `${c.court_name} (${c.court_code})`,
                    }))}
                    onChange={(e) => form.setData('target', e.target.value)}
                />
            </FormField>
            <FormField id="homologation-cred" label={t.credential} required error={form.errors.credential_id}>
                <Select
                    name="credential_id"
                    value={form.data.credential_id}
                    options={ownActiveA1.map((c) => ({ value: String(c.id), label: `${c.label} — ${c.subject_cn}` }))}
                    onChange={(e) => form.setData('credential_id', e.target.value)}
                />
            </FormField>
            <Button type="submit" variant="secondary" disabled={form.processing}>
                {t.submit}
            </Button>
        </form>
    );
}

/** Isolated homologation probe panel (admin-only, synthetic data only, never touches real cases). */
export default function HomologationPanel({ enabled, courts, ownActiveA1 }: Props) {
    const activeCourts = courts.filter((c) => c.enabled);
    const runnable = enabled && activeCourts.length > 0;
    return (
        <SectionCard id="cred-homologation" title={t.title} description={t.description} className="space-y-4">
            <div>
                <Badge tone="warning">{t.badge}</Badge>
            </div>
            <Notice tone="warning" data-cred="homologation-warning">
                {t.warning}
            </Notice>
            {!runnable ? (
                <Notice tone="neutral" data-cred="homologation-disabled">
                    {t.disabled}
                </Notice>
            ) : ownActiveA1.length === 0 ? (
                <Notice tone="info" data-cred="homologation-no-a1">
                    {t.noA1}
                </Notice>
            ) : (
                <HomologationForm courts={activeCourts} ownActiveA1={ownActiveA1} />
            )}
        </SectionCard>
    );
}
