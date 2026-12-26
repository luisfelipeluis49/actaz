import { Head, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { Notice, SectionCard } from '../../../components/adm/AdmUi';
import { PageFlash } from '../../../components/PageFlash';
import { Button, FormField, Input, Textarea } from '../../../components/ui';
import { securityText } from '../../../i18n/security';
import { unreadableText } from '../../../i18n/unreadable';
import ErpLayout from '../../../layouts/ErpLayout';

interface Governance {
    dpo_name: string | null;
    dpo_email: string | null;
    dpo_phone: string | null;
    ripd_vault_document_id: number | null;
    ripd_document_title: string | null;
    ripd_version: string | null;
    ripd_date: string | null;
    last_reviewed_on: string | null;
    needs_review: boolean;
    notes: string | null;
    notes_unreadable: boolean;
    revision: number;
}

function useGovernanceForm(governance: Governance) {
    const form = useForm({
        expected_revision: governance.revision,
        dpo_name: governance.dpo_name ?? '',
        dpo_email: governance.dpo_email ?? '',
        dpo_phone: governance.dpo_phone ?? '',
        ripd_vault_document_id: governance.ripd_vault_document_id,
        ripd_version: governance.ripd_version ?? '',
        ripd_date: governance.ripd_date ?? '',
        last_reviewed_on: governance.last_reviewed_on ?? '',
        notes: governance.notes ?? '',
    });
    const submit = (e: FormEvent) => {
        e.preventDefault();
        form.transform((d) => ({
            ...d,
            ripd_date: d.ripd_date === '' ? null : d.ripd_date,
            last_reviewed_on: d.last_reviewed_on === '' ? null : d.last_reviewed_on,
        }));
        form.patch('/adm/lgpd/governanca');
    };
    return { form, submit };
}

type GovernanceForm = ReturnType<typeof useGovernanceForm>['form'];
type TextKey = 'dpo_name' | 'dpo_email' | 'dpo_phone' | 'ripd_version' | 'ripd_date' | 'last_reviewed_on';

const FIELDS: { name: TextKey; label: string; type: string }[] = [
    { name: 'dpo_name', label: 'Nome do Encarregado (DPO)', type: 'text' },
    { name: 'dpo_email', label: 'E-mail do DPO', type: 'email' },
    { name: 'dpo_phone', label: 'Telefone do DPO', type: 'text' },
    { name: 'ripd_version', label: 'Versão do RIPD', type: 'text' },
    { name: 'ripd_date', label: 'Data do RIPD', type: 'date' },
    { name: 'last_reviewed_on', label: 'Data da última revisão', type: 'date' },
];

function GovernanceFields({ form }: { form: GovernanceForm }) {
    return (
        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
            {FIELDS.map(({ name, label, type }) => (
                <FormField key={name} label={label} error={form.errors[name]}>
                    <Input type={type} value={form.data[name]} onChange={(e) => form.setData(name, e.target.value)} />
                </FormField>
            ))}
        </div>
    );
}

function NotesField({ form, unreadable }: { form: GovernanceForm; unreadable: boolean }) {
    return (
        <FormField
            label="Observações internas"
            hint={unreadable ? unreadableText.fieldHint : undefined}
            error={form.errors.notes}
        >
            <Textarea rows={3} value={form.data.notes} onChange={(e) => form.setData('notes', e.target.value)} />
        </FormField>
    );
}

export default function LgpdGovernance({ governance }: { governance: Governance }) {
    const { form, submit } = useGovernanceForm(governance);
    return (
        <ErpLayout
            title={securityText.governanceTitle}
            description="Encarregado (DPO), relatório de impacto (RIPD) e revisão anual."
        >
            <Head title={securityText.governanceTitle} />
            <div className="space-y-6">
                <PageFlash errors="none" className="" />
                {governance.needs_review && (
                    <Notice tone="warning">
                        Lembrete: a revisão de governança LGPD / RIPD está pendente ou tem mais de 12 meses.
                    </Notice>
                )}
                <SectionCard
                    className="max-w-2xl"
                    title="Encarregado (DPO) e RIPD"
                    description="Os dados do Encarregado (DPO) são exibidos na página pública de Privacidade (/privacidade). O registro de atividades de tratamento (ROPA) está documentado em docs/domain/ropa.md."
                >
                    <form onSubmit={submit} className="space-y-4">
                        <GovernanceFields form={form} />
                        {governance.ripd_document_title && (
                            <p className="text-xs text-foreground">
                                Documento RIPD no Cofre: <strong>{governance.ripd_document_title}</strong>
                            </p>
                        )}
                        <NotesField form={form} unreadable={governance.notes_unreadable} />
                        <Button type="submit" loading={form.processing}>
                            Salvar governança
                        </Button>
                    </form>
                </SectionCard>
            </div>
        </ErpLayout>
    );
}
