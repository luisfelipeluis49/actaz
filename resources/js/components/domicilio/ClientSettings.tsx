import { Form, router } from '@inertiajs/react';

import { formatTimestampBR } from '../../i18n/cases';
import { unreadableText } from '../../i18n/unreadable';
import { SectionCard } from '../deadlines/surface';
import { Button, FormField, Input, Select, useConfirm } from '../ui';

/** A client company's API credentials, monitoring switch and company data (#82). */

export interface Credential {
    present: boolean;
    /** Stored, and no key opens them. */
    unreadable: boolean;
    tenant_known: boolean;
    tested_at: string | null;
    test_ok: boolean | null;
    updated_at: string | null;
}

export interface ClientDetail {
    id: number;
    legal_name: string;
    cnpj: string;
    legal_nature: string;
    monitoring_enabled: boolean;
    monitoring_changed_at: string | null;
    last_listed_at: string | null;
    last_list_error: string | null;
    listed_through: string | null;
    contract_ended_on: string | null;
}

function credentialText(credential: Credential) {
    if (credential.unreadable) {
        return unreadableText.domicilioSecret;
    }
    const stored = credential.present
        ? `Cadastradas${credential.updated_at ? ` (atualizadas em ${formatTimestampBR(credential.updated_at)})` : ''}. Elas ficam criptografadas e não podem ser exibidas.`
        : 'Não cadastradas.';
    const tested = credential.tested_at
        ? ` Último teste em ${formatTimestampBR(credential.tested_at)}: ${credential.test_ok ? 'funcionando' : 'falhou'}.`
        : '';
    return stored + tested;
}

function CredentialForm({ base, present }: { base: string; present: boolean }) {
    return (
        <Form
            action={`${base}/credenciais`}
            method="put"
            options={{ preserveScroll: true }}
            resetOnSuccess
            className="mb-4 grid gap-3 md:grid-cols-3"
            noValidate
        >
            {({ errors, processing }) => (
                <>
                    <FormField id="cred-client_id" label="client_id" error={errors.client_id}>
                        <Input name="client_id" autoComplete="off" />
                    </FormField>
                    <FormField id="cred-client_secret" label="client_secret" error={errors.client_secret}>
                        <Input name="client_secret" type="password" autoComplete="new-password" />
                    </FormField>
                    <div className="flex items-end">
                        <Button type="submit" variant="secondary" disabled={processing}>
                            {present ? 'Substituir credenciais' : 'Salvar credenciais'}
                        </Button>
                    </div>
                </>
            )}
        </Form>
    );
}

function RevokeCredentials({ base }: { base: string }) {
    const confirm = useConfirm();
    const revoke = async () => {
        const question = {
            title: 'Revogar as credenciais?',
            description: 'Elas serão apagadas e o monitoramento será desligado.',
            confirmLabel: 'Revogar credenciais',
            tone: 'danger' as const,
        };
        if (await confirm(question)) router.delete(`${base}/credenciais`, { preserveScroll: true });
    };
    return (
        <Button variant="danger" onClick={revoke}>
            Revogar credenciais
        </Button>
    );
}

function CredentialActions({ base }: { base: string }) {
    return (
        <div className="flex flex-wrap gap-2">
            <Button
                variant="secondary"
                onClick={() => router.post(`${base}/teste-conexao`, {}, { preserveScroll: true })}
            >
                Testar conexão
            </Button>
            <RevokeCredentials base={base} />
        </div>
    );
}

export function CredentialsSection({
    base,
    credential,
    canManage,
    connectionError,
}: {
    base: string;
    credential: Credential;
    canManage: boolean;
    connectionError?: string;
}) {
    return (
        <SectionCard
            id="credentials"
            title="Credenciais da API"
            description={credentialText(credential)}
            className="mb-6"
        >
            {canManage && (
                <>
                    <CredentialForm base={base} present={credential.present} />
                    {credential.present && <CredentialActions base={base} />}
                    {connectionError && (
                        <p role="alert" className="mt-2 text-xs font-medium text-danger">
                            {connectionError}
                        </p>
                    )}
                </>
            )}
        </SectionCard>
    );
}

export function MonitoringSection({ base, client, error }: { base: string; client: ClientDetail; error?: string }) {
    const enabled = client.monitoring_enabled;
    return (
        <SectionCard
            id="monitoring"
            title="Monitoramento"
            description={
                enabled ? 'Ligado: o ActaZ lista as comunicações desta empresa (sem abrir o teor).' : 'Desligado.'
            }
            className="mb-6"
        >
            <Button
                variant={enabled ? 'secondary' : 'primary'}
                disabled={Boolean(client.contract_ended_on)}
                aria-describedby={error ? 'monitoring-error' : undefined}
                onClick={() => router.put(`${base}/monitoramento`, { enabled: !enabled }, { preserveScroll: true })}
            >
                {enabled ? 'Desligar monitoramento' : 'Ligar monitoramento'}
            </Button>
            {error && (
                <p id="monitoring-error" role="alert" className="mt-2 text-xs font-medium text-danger">
                    {error}
                </p>
            )}
        </SectionCard>
    );
}

function CompanyFields({ client, errors }: { client: ClientDetail; errors: Record<string, string> }) {
    return (
        <>
            <FormField id="company-legal_name" label="Razão social" error={errors.legal_name}>
                <Input name="legal_name" defaultValue={client.legal_name} />
            </FormField>
            <FormField id="company-legal_nature" label="Natureza jurídica" error={errors.legal_nature}>
                <Select name="legal_nature" defaultValue={client.legal_nature}>
                    <option value="private">Pessoa jurídica de direito privado</option>
                    <option value="public">Pessoa jurídica de direito público</option>
                </Select>
            </FormField>
            <FormField
                id="company-contract_ended_on"
                label="Término do contrato"
                error={errors.contract_ended_on}
                hint="Ao informar, as credenciais são apagadas e o monitoramento é desligado."
            >
                <Input name="contract_ended_on" type="date" defaultValue={client.contract_ended_on ?? ''} />
            </FormField>
        </>
    );
}

export function CompanySection({ base, client }: { base: string; client: ClientDetail }) {
    return (
        <SectionCard id="company" title="Dados da empresa" className="mb-6">
            <Form
                action={base}
                method="put"
                options={{ preserveScroll: true }}
                className="grid gap-3 md:grid-cols-3"
                noValidate
            >
                {({ errors, processing }) => (
                    <>
                        <CompanyFields client={client} errors={errors} />
                        <div className="md:col-span-3">
                            <Button type="submit" variant="secondary" disabled={processing}>
                                Salvar dados
                            </Button>
                        </div>
                    </>
                )}
            </Form>
        </SectionCard>
    );
}
