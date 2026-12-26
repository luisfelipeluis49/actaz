import { Head, useForm } from '@inertiajs/react';
import type { FormEvent, ReactNode } from 'react';

import { checkClass, SectionCard } from '../../../components/adm/AdmUi';
import { PageFlash } from '../../../components/PageFlash';
import { Button, FormField, Input, Select, Textarea } from '../../../components/ui';
import { whatsappLevelNote } from '../../../i18n/case-access';
import { securityText } from '../../../i18n/security';
import ErpLayout from '../../../layouts/ErpLayout';

type Level = 'normal' | 'confidencial';

interface Policy {
    default_case_confidentiality_level: Level;
    default_vault_confidentiality_level: Level;
    idle_timeout_minutes: number | null;
    max_session_age_hours: number | null;
    require_2fa_for_admins: boolean;
    min_password_length: number;
    require_password_complexity: boolean;
    anpd_notification_deadline_text: string;
    backups_note: string | null;
    revision: number;
}

function usePolicyForm(policy: Policy) {
    const form = useForm({
        expected_revision: policy.revision,
        default_case_confidentiality_level: policy.default_case_confidentiality_level,
        default_vault_confidentiality_level: policy.default_vault_confidentiality_level,
        idle_timeout_minutes: policy.idle_timeout_minutes ?? '',
        max_session_age_hours: policy.max_session_age_hours ?? '',
        require_2fa_for_admins: policy.require_2fa_for_admins,
        min_password_length: policy.min_password_length,
        require_password_complexity: policy.require_password_complexity,
        anpd_notification_deadline_text: policy.anpd_notification_deadline_text,
        backups_note: policy.backups_note ?? '',
    });
    const submit = (e: FormEvent) => {
        e.preventDefault();
        form.transform((data) => ({
            ...data,
            idle_timeout_minutes: data.idle_timeout_minutes === '' ? null : Number(data.idle_timeout_minutes),
            max_session_age_hours: data.max_session_age_hours === '' ? null : Number(data.max_session_age_hours),
            min_password_length: Number(data.min_password_length),
        }));
        form.patch('/adm/seguranca');
    };
    return { form, submit };
}

type PolicyForm = ReturnType<typeof usePolicyForm>['form'];
type LevelKey = 'default_case_confidentiality_level' | 'default_vault_confidentiality_level';
type CheckKey = 'require_2fa_for_admins' | 'require_password_complexity';

const CASE_LEVELS = [
    { value: 'confidencial', label: 'Confidencial' },
    { value: 'normal', label: 'Normal' },
];
const VAULT_LEVELS = [...CASE_LEVELS].reverse();

function LevelField({
    form,
    name,
    label,
    hint,
    options,
}: {
    form: PolicyForm;
    name: LevelKey;
    label: string;
    hint?: string;
    options: typeof CASE_LEVELS;
}) {
    return (
        <FormField label={label} hint={hint}>
            <Select
                value={form.data[name]}
                onChange={(e) => form.setData(name, e.target.value as Level)}
                options={options}
            />
        </FormField>
    );
}

function Check({
    form,
    name,
    className,
    children,
}: {
    form: PolicyForm;
    name: CheckKey;
    className?: string;
    children: ReactNode;
}) {
    return (
        <label className={`flex items-center gap-2 text-sm text-foreground ${className ?? ''}`}>
            <input
                type="checkbox"
                className={checkClass}
                checked={form.data[name]}
                onChange={(e) => form.setData(name, e.target.checked)}
            />
            {children}
        </label>
    );
}

function SessionFields({ form, lifetime }: { form: PolicyForm; lifetime: number }) {
    return (
        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
            <p className="text-sm text-foreground-muted sm:col-span-2">
                Ao atingir um destes limites, a pessoa precisa entrar de novo com a senha (e com o código do 2FA, se
                estiver ativo). Com qualquer um deles preenchido, a opção “Manter conectado” deixa de valer para todos
                os membros, também quando trabalham em outro escritório: depois de {lifetime} minutos sem uso, a senha é
                pedida mesmo que o limite seja maior. Isso não desconecta os outros aparelhos da pessoa: cada um segue
                esta mesma regra.
            </p>
            <FormField label="Timeout de inatividade (minutos)">
                <Input
                    type="number"
                    min={5}
                    max={1440}
                    value={form.data.idle_timeout_minutes}
                    onChange={(e) => form.setData('idle_timeout_minutes', e.target.value)}
                    placeholder="Opcional"
                />
            </FormField>
            <FormField label="Duração máxima da sessão (horas)">
                <Input
                    type="number"
                    min={1}
                    max={720}
                    value={form.data.max_session_age_hours}
                    onChange={(e) => form.setData('max_session_age_hours', e.target.value)}
                    placeholder="Opcional"
                />
            </FormField>
        </div>
    );
}

function PasswordFields({ form }: { form: PolicyForm }) {
    return (
        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
            <FormField label="Tamanho mínimo da senha">
                <Input
                    type="number"
                    min={8}
                    max={128}
                    value={form.data.min_password_length}
                    onChange={(e) => form.setData('min_password_length', Number(e.target.value))}
                />
            </FormField>
            <Check form={form} name="require_password_complexity" className="sm:pt-6">
                Exigir maiúsculas, minúsculas e número
            </Check>
        </div>
    );
}

function NoticeFields({ form }: { form: PolicyForm }) {
    return (
        <>
            <FormField label="Texto do prazo referencial da ANPD (Art. 48 LGPD)">
                <Input
                    value={form.data.anpd_notification_deadline_text}
                    onChange={(e) => form.setData('anpd_notification_deadline_text', e.target.value)}
                />
            </FormField>
            <FormField label="Observações sobre rotina de backups">
                <Textarea
                    rows={3}
                    value={form.data.backups_note}
                    onChange={(e) => form.setData('backups_note', e.target.value)}
                />
            </FormField>
        </>
    );
}

function PolicySection({ policy, lifetime }: { policy: Policy; lifetime: number }) {
    const { form, submit } = usePolicyForm(policy);
    return (
        <SectionCard title="Regras de sigilo e acesso" className="max-w-2xl">
            <form onSubmit={submit} className="space-y-4">
                <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
                    <LevelField
                        form={form}
                        name="default_case_confidentiality_level"
                        label="Nível padrão de novos processos"
                        hint={whatsappLevelNote}
                        options={CASE_LEVELS}
                    />
                    <LevelField
                        form={form}
                        name="default_vault_confidentiality_level"
                        label="Nível padrão de documentos do Cofre"
                        options={VAULT_LEVELS}
                    />
                </div>
                <SessionFields form={form} lifetime={lifetime} />
                <Check form={form} name="require_2fa_for_admins">
                    Exigir autenticação em duas etapas (2FA) para administradores
                </Check>
                <PasswordFields form={form} />
                <NoticeFields form={form} />
                <Button type="submit" loading={form.processing}>
                    Salvar política
                </Button>
            </form>
        </SectionCard>
    );
}

interface SecurityPolicyProps {
    policy: Policy;
    session_lifetime_minutes: number;
}

export default function SecurityPolicy({ policy, session_lifetime_minutes }: SecurityPolicyProps) {
    return (
        <ErpLayout
            title={securityText.securityPolicyTitle}
            description="Sigilo padrão, sessões, senhas e prazos de comunicação do escritório."
        >
            <Head title={securityText.securityPolicyTitle} />
            <div className="space-y-6">
                <PageFlash errors="none" className="" />
                <PolicySection policy={policy} lifetime={session_lifetime_minutes} />
            </div>
        </ErpLayout>
    );
}
