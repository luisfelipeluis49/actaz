import { Head, router, useForm } from '@inertiajs/react';
import type { ComponentProps, FormEvent } from 'react';

import { Notice, PageFlash } from '../../../components/adm/AdmUi';
import { useGuardedVisit } from '../../../components/adm/useGuardedVisit';
import { SetupSteps, WebhookAddress } from '../../../components/adm/whatsapp/SetupSteps';
import { Badge, Button, Facts, FormField, Input, Section } from '../../../components/ui';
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
    webhook_url: string;
    app_secret_configured?: boolean;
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
    hint,
    ...input
}: { form: ConnectionForm; name: FieldKey; label: string; hint?: string } & Omit<
    ComponentProps<typeof Input>,
    'form' | 'name' | 'value' | 'onChange'
>) {
    return (
        <FormField id={name} label={label} hint={hint} error={form.errors[name]} required={input.required}>
            <Input {...input} value={form.data[name]} onChange={(e) => form.setData(name, e.target.value)} />
        </FormField>
    );
}

function Disconnect({ firmId }: { firmId: number }) {
    const { submitting, run } = useGuardedVisit();
    const disconnect = () =>
        run(
            (done) =>
                router.delete(`/adm/whatsapp/${firmId}`, {
                    preserveScroll: true,
                    ...done,
                }),
            {
                title: 'Desconectar o WhatsApp?',
                description: 'As mensagens deixam de ser enviadas e recebidas até uma nova conexão.',
                confirmLabel: whatsappText.actions.disconnect,
                tone: 'danger',
            },
        );
    return (
        <Button variant="danger" size="sm" loading={submitting} onClick={disconnect}>
            {whatsappText.actions.disconnect}
        </Button>
    );
}

function StatusLine({ connection }: { connection: ConnectionProp | null }) {
    const statusLabel = connection
        ? (whatsappText.connectionStatus[connection.status] ?? connection.status)
        : whatsappText.connectionStatus.notConfigured;
    return (
        <div className="flex items-center gap-2">
            <Badge tone={connection?.status === 'connected' ? 'success' : 'neutral'}>{statusLabel}</Badge>
            {connection && <span className="text-xs text-foreground-muted">Revisão #{connection.revision}</span>}
        </div>
    );
}

function ConnectionDetails({ connection }: { connection: ConnectionProp }) {
    const configured = `${connection.configured_by_name ?? '—'} em ${formatTs(connection.configured_at)}`;
    return (
        <Facts
            className="mt-4"
            items={[
                {
                    label: whatsappText.hints.lastWebhook,
                    value: connection.last_webhook_at ? formatTs(connection.last_webhook_at) : null,
                },
                { label: whatsappText.hints.configuredBy, value: configured },
            ]}
        />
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
                hint={whatsappText.setup.verifyTokenHint}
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

export default function AdmWhatsapp(props: Props) {
    const { firm, connection, provider_configured = true, webhook_url, app_secret_configured = true } = props;
    const connected = connection?.status === 'connected';
    return (
        <ErpLayout firmName={firm.name} title={whatsappText.admTitle} description={whatsappText.admSubtitle}>
            <Head title={whatsappText.admTitle} />
            <div className="space-y-6">
                <PageFlash errors="none" className="" />
                {!provider_configured && <Notice tone="warning">{whatsappText.hints.providerNotConfigured}</Notice>}
                {!app_secret_configured && <Notice tone="warning">{whatsappText.setup.secretMissing}</Notice>}
                <WebhookAddress url={webhook_url} />
                <SetupSteps />
                <Section
                    title="Status da conexão"
                    actions={connected && <Disconnect firmId={firm.id} />}
                    className="max-w-3xl"
                >
                    <StatusLine connection={connection} />
                    {connection && <ConnectionDetails connection={connection} />}
                    <Notice tone="warning" className="mt-4 text-xs">
                        {whatsappText.hints.dedicatedNumber}
                    </Notice>
                    <ConnectionFormView firmId={firm.id} connection={connection} />
                </Section>
            </div>
        </ErpLayout>
    );
}
