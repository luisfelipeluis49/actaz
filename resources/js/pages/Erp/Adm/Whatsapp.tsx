import { router, useForm } from '@inertiajs/react';
import type { ComponentProps, FormEvent } from 'react';

import { Notice, Term } from '../../../components/adm/AdmUi';
import { Badge, Button, Card, FormField, Input } from '../../../components/ui';
import { whatsappText } from '../../../i18n/whatsapp';
import ErpLayout from '../../../layouts/ErpLayout';

interface FirmProp {
    id: number;
    name: string;
}

interface ConnectionProp {
    id: number;
    waba_id: string;
    phone_number_id: string;
    display_phone_number: string | null;
    status: 'connected' | 'disconnected' | 'error';
    revision: number;
    configured_at: number | null;
    configured_by_name: string | null;
    last_webhook_at: number | null;
    last_error_code: string | null;
    has_access_token: boolean;
    has_verify_token: boolean;
}

interface Props {
    firm: FirmProp;
    connection: ConnectionProp | null;
    provider_configured?: boolean;
}

function formatTs(ts: number | null): string {
    if (!ts) return '—';
    return new Intl.DateTimeFormat('pt-BR', {
        dateStyle: 'short',
        timeStyle: 'short',
        timeZone: 'America/Sao_Paulo',
    }).format(new Date(ts * 1000));
}

function useConnectionForm(firmId: number, connection: ConnectionProp | null) {
    const form = useForm({
        waba_id: connection?.waba_id ?? '',
        phone_number_id: connection?.phone_number_id ?? '',
        display_phone_number: connection?.display_phone_number ?? '',
        access_token: '',
        verify_token: '',
        expected_revision: connection?.revision ?? null,
    });
    const submit = (e: FormEvent) => {
        e.preventDefault();
        form.post(`/adm/whatsapp/${firmId}`, {
            preserveScroll: true,
            onSuccess: () => {
                form.setData('access_token', '');
                form.setData('verify_token', '');
            },
        });
    };
    return { form, submit };
}

type ConnectionForm = ReturnType<typeof useConnectionForm>['form'];
type FieldKey = 'waba_id' | 'phone_number_id' | 'display_phone_number' | 'access_token' | 'verify_token';

function Field({
    form,
    name,
    label,
    ...input
}: { form: ConnectionForm; name: FieldKey; label: string } & Omit<
    ComponentProps<typeof Input>,
    'form' | 'name' | 'value' | 'onChange'
>) {
    return (
        <FormField id={name} label={label} error={form.errors[name]} required={input.required}>
            <Input {...input} value={form.data[name]} onChange={(e) => form.setData(name, e.target.value)} />
        </FormField>
    );
}

function StatusHeader({ firmId, connection }: { firmId: number; connection: ConnectionProp | null }) {
    const statusLabel = connection
        ? (whatsappText.connectionStatus[connection.status] ?? connection.status)
        : whatsappText.connectionStatus.notConfigured;
    return (
        <div className="flex flex-wrap items-center justify-between gap-3 border-b border-border pb-4">
            <div>
                <span className="text-xs font-medium tracking-wide text-foreground-muted uppercase">
                    Status da conexão
                </span>
                <div className="mt-1 flex items-center gap-2">
                    <Badge tone={connection?.status === 'connected' ? 'success' : 'neutral'}>{statusLabel}</Badge>
                    {connection && (
                        <span className="text-xs text-foreground-muted">Revisão #{connection.revision}</span>
                    )}
                </div>
            </div>
            {connection && connection.status === 'connected' && (
                <Button
                    variant="danger"
                    size="sm"
                    onClick={() => router.delete(`/adm/whatsapp/${firmId}`, { preserveScroll: true })}
                >
                    {whatsappText.actions.disconnect}
                </Button>
            )}
        </div>
    );
}

function ConnectionDetails({ connection }: { connection: ConnectionProp }) {
    return (
        <dl className="mt-4 grid grid-cols-1 gap-3 sm:grid-cols-2">
            <Term label={whatsappText.hints.lastWebhook}>{formatTs(connection.last_webhook_at)}</Term>
            <Term label={whatsappText.hints.configuredBy}>
                {connection.configured_by_name ?? '—'} em {formatTs(connection.configured_at)}
            </Term>
        </dl>
    );
}

function TokenFields({ form, connection }: { form: ConnectionForm; connection: ConnectionProp | null }) {
    const saved = '•••••••• (salvo)';
    return (
        <>
            <Field
                form={form}
                name="access_token"
                label={whatsappText.fields.accessToken}
                type="password"
                autoComplete="new-password"
                placeholder={connection?.has_access_token ? saved : ''}
            />
            <Field
                form={form}
                name="verify_token"
                label={whatsappText.fields.verifyToken}
                type="password"
                autoComplete="new-password"
                placeholder={connection?.has_verify_token ? saved : ''}
            />
            {connection && <p className="text-xs text-foreground-muted">{whatsappText.hints.tokenHidden}</p>}
        </>
    );
}

function ConnectionFormView({ firmId, connection }: { firmId: number; connection: ConnectionProp | null }) {
    const { form, submit } = useConnectionForm(firmId, connection);
    return (
        <form onSubmit={submit} className="mt-5 space-y-4">
            <Field form={form} name="waba_id" label={whatsappText.fields.wabaId} required />
            <Field form={form} name="phone_number_id" label={whatsappText.fields.phoneNumberId} required />
            <Field
                form={form}
                name="display_phone_number"
                label={whatsappText.fields.displayPhoneNumber}
                placeholder="+55 11 99999-9999"
            />
            <TokenFields form={form} connection={connection} />
            {form.errors.expected_revision && (
                <p role="alert" className="text-sm font-medium text-danger">
                    {form.errors.expected_revision}
                </p>
            )}
            <div className="pt-2">
                <Button type="submit" loading={form.processing}>
                    {whatsappText.actions.save}
                </Button>
            </div>
        </form>
    );
}

export default function AdmWhatsapp({ firm, connection, provider_configured = true }: Props) {
    return (
        <ErpLayout firmName={firm.name} title={whatsappText.admTitle}>
            <div className="mx-auto max-w-3xl space-y-6">
                <p className="text-sm text-foreground-muted">{whatsappText.admSubtitle}</p>
                {!provider_configured && <Notice tone="warning">{whatsappText.hints.providerNotConfigured}</Notice>}
                <Card className="p-5">
                    <StatusHeader firmId={firm.id} connection={connection} />
                    {connection && <ConnectionDetails connection={connection} />}
                    <Notice tone="warning" className="mt-4 text-xs">
                        {whatsappText.hints.dedicatedNumber}
                    </Notice>
                    <ConnectionFormView firmId={firm.id} connection={connection} />
                </Card>
            </div>
        </ErpLayout>
    );
}
