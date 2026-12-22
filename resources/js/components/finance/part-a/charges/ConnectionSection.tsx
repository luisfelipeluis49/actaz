import { type InertiaFormProps, router, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { paymentChargeText as t } from '../../../../i18n/finance';
import { useSingleFlight } from '../../../../lib/useSingleFlight';
import { Button, Card, FormField, Input, Select, useConfirm } from '../../../ui';
import { FieldError, MutedText, SectionTitle } from '../shared';
import { type Account, type Connection, datePtBr } from './types';

type ConnectData = { provider: string; environment: string; api_key: string; settlement_account_id: string };

function ProviderFields({ connect }: { connect: InertiaFormProps<ConnectData> }) {
    return (
        <>
            <FormField label={t.provider}>
                <Select
                    value={connect.data.provider}
                    onChange={(event) => connect.setData('provider', event.target.value)}
                >
                    <option value="asaas">Asaas</option>
                    <option value="efi" disabled>
                        {t.efiComingSoon}
                    </option>
                </Select>
            </FormField>
            <FormField label={t.environment}>
                <Select
                    value={connect.data.environment}
                    onChange={(event) => connect.setData('environment', event.target.value)}
                >
                    <option value="sandbox">{t.sandbox}</option>
                    <option value="producao">{t.production}</option>
                </Select>
            </FormField>
        </>
    );
}

function ConnectForm({ activeBankAccounts }: { activeBankAccounts: Account[] }) {
    const connect = useForm<ConnectData>({
        provider: 'asaas',
        environment: 'sandbox',
        api_key: '',
        settlement_account_id: String(activeBankAccounts[0]?.id ?? ''),
    });
    const connectErrors = connect.errors as unknown as Record<string, string | undefined>;
    function submitConnect(event: FormEvent) {
        event.preventDefault();
        connect.transform((data) => ({ ...data, settlement_account_id: Number(data.settlement_account_id) }));
        connect.post('/erp/financeiro/cobrancas/conexao', { onSuccess: () => connect.reset('api_key') });
    }
    return (
        <form onSubmit={submitConnect} className="grid gap-3 sm:grid-cols-2">
            <ProviderFields connect={connect} />
            <FormField label={t.apiKey} error={connect.errors.api_key} className="sm:col-span-2">
                <Input
                    type="password"
                    autoComplete="new-password"
                    value={connect.data.api_key}
                    onChange={(event) => connect.setData('api_key', event.target.value)}
                    required
                />
            </FormField>
            <SettlementSelect
                label={t.bankReceiptAccount}
                accounts={activeBankAccounts}
                value={connect.data.settlement_account_id}
                onChange={(value) => connect.setData('settlement_account_id', value)}
                placeholder={t.select}
            />
            <FieldError message={connectErrors.connection} className="sm:col-span-2" />
            <Button type="submit" variant="secondary" disabled={connect.processing || activeBankAccounts.length === 0}>
                {t.connectAsaas}
            </Button>
        </form>
    );
}

type SettlementSelectProps = {
    label: string;
    accounts: Account[];
    value: string;
    onChange: (value: string) => void;
    placeholder?: string;
    className?: string;
};

function SettlementSelect({
    label,
    accounts,
    value,
    onChange,
    placeholder,
    className = 'sm:col-span-2',
}: SettlementSelectProps) {
    return (
        <FormField label={label} className={className}>
            <Select value={value} onChange={(event) => onChange(event.target.value)} required placeholder={placeholder}>
                {accounts.map((account) => (
                    <option key={account.id} value={account.id}>
                        {account.name}
                    </option>
                ))}
            </Select>
        </FormField>
    );
}

function useConnectionActions(connection: Connection) {
    const confirm = useConfirm();
    const { run, sending } = useSingleFlight();
    const post = (action: string, ask?: () => Promise<boolean>) =>
        void run((done) => {
            const url = `/erp/financeiro/cobrancas/conexao/${connection.id}/${action}`;
            router.post(url, {}, { onFinish: done });
        }, ask);
    const disconnect = () =>
        post('desconexao', () =>
            confirm({
                title: 'Desconectar o provedor?',
                description: t.confirmDisconnect,
                confirmLabel: t.disconnect,
                tone: 'danger',
            }),
        );
    return { post, disconnect, sending };
}

function ConnectionActions({ connection }: { connection: Connection }) {
    const { post, disconnect, sending } = useConnectionActions(connection);
    return (
        <div className="flex flex-wrap gap-2">
            <Button variant="secondary" disabled={sending} onClick={() => post('validacao')}>
                {t.validateConnection}
            </Button>
            <Button variant="secondary" disabled={sending} onClick={() => post('token')}>
                {t.regenerateWebhookToken}
            </Button>
            <Button variant="secondary" disabled={sending} onClick={disconnect}>
                {t.disconnect}
            </Button>
        </div>
    );
}

function RotateForm({ connection }: { connection: Connection }) {
    const rotate = useForm({ api_key: '' });
    function submitRotate(event: FormEvent) {
        event.preventDefault();
        rotate.put(`/erp/financeiro/cobrancas/conexao/${connection.id}/credenciais`, {
            onSuccess: () => rotate.reset('api_key'),
        });
    }
    return (
        <form onSubmit={submitRotate} className="grid items-end gap-2 sm:grid-cols-[1fr_auto]">
            <FormField label={t.newApiKey}>
                <Input
                    type="password"
                    autoComplete="new-password"
                    value={rotate.data.api_key}
                    onChange={(event) => rotate.setData('api_key', event.target.value)}
                    required
                />
            </FormField>
            <Button type="submit" variant="secondary" disabled={rotate.processing}>
                {t.rotateCredentials}
            </Button>
        </form>
    );
}

function AccountForm({ connection, activeBankAccounts }: { connection: Connection; activeBankAccounts: Account[] }) {
    const settlementAccount = useForm({ settlement_account_id: String(connection.account_id ?? '') });
    function submitAccount(event: FormEvent) {
        event.preventDefault();
        settlementAccount.transform((data) => ({ settlement_account_id: Number(data.settlement_account_id) }));
        settlementAccount.put(`/erp/financeiro/cobrancas/conexao/${connection.id}/conta`);
    }
    return (
        <form onSubmit={submitAccount} className="grid items-end gap-2 sm:grid-cols-[1fr_auto]">
            <SettlementSelect
                label={t.receiptAccount}
                accounts={activeBankAccounts}
                value={settlementAccount.data.settlement_account_id}
                onChange={(value) => settlementAccount.setData('settlement_account_id', value)}
                className=""
            />
            <Button type="submit" variant="secondary" disabled={settlementAccount.processing}>
                {t.saveAccount}
            </Button>
        </form>
    );
}

type ManageProps = { connection: Connection; webhookUrl: string | null; activeBankAccounts: Account[] };

function ConnectionManage({ connection, webhookUrl, activeBankAccounts }: ManageProps) {
    return (
        <div className="grid gap-4">
            <p className="text-sm">
                {t.credentials} {datePtBr(connection.configured_at)}. {t.credentialsHidden}
            </p>
            <p className="text-sm break-all">
                {t.webhookUrl}: <code className="font-mono break-all">{webhookUrl}</code>
            </p>
            <ConnectionActions connection={connection} />
            <RotateForm connection={connection} />
            <AccountForm connection={connection} activeBankAccounts={activeBankAccounts} />
        </div>
    );
}

function ConnectionStatus({ connection }: { connection: Connection | null }) {
    if (!connection) return <MutedText className="mt-1">{t.noProvider}</MutedText>;
    return (
        <MutedText className="mt-1">
            {connection.provider === 'asaas' ? 'Asaas' : 'Efí'} ·{' '}
            {connection.environment === 'sandbox' ? t.testEnvironment : t.production} ·{' '}
            {connection.status === 'active' ? t.connected : t.disconnected}
        </MutedText>
    );
}

/** Payment-provider connection (administrators only): connect, validate, rotate, settlement account. */
export function ConnectionSection({
    connection,
    webhookUrl,
    activeBankAccounts,
}: Omit<ManageProps, 'connection'> & { connection: Connection | null }) {
    return (
        <Card as="section" aria-labelledby="connection-heading" className="grid gap-4 p-4 sm:p-5">
            <div>
                <SectionTitle id="connection-heading" size="lg">
                    {t.providerConnection}
                </SectionTitle>
                <ConnectionStatus connection={connection} />
            </div>
            {!connection && <ConnectForm activeBankAccounts={activeBankAccounts} />}
            {connection && (
                <ConnectionManage
                    connection={connection}
                    webhookUrl={webhookUrl}
                    activeBankAccounts={activeBankAccounts}
                />
            )}
        </Card>
    );
}
