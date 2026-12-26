import { Head, router, useForm, usePage } from '@inertiajs/react';
import type { ComponentProps, FormEvent } from 'react';

import { Notice } from '../../../components/adm/AdmUi';
import { PageFlash } from '../../../components/PageFlash';
import { useGuardedVisit } from '../../../components/adm/useGuardedVisit';
import {
    CheckAgain,
    type ConnectionProp,
    ConnectionStatus,
    showStatus,
} from '../../../components/adm/whatsapp/ConnectionStatus';
import { RegisterNumber } from '../../../components/adm/whatsapp/RegisterNumber';
import { SetupSteps, TestNumberSteps, WebhookAddress } from '../../../components/adm/whatsapp/SetupSteps';
import { Button, FormField, Input, Section } from '../../../components/ui';
import { whatsappText } from '../../../i18n/whatsapp';
import ErpLayout from '../../../layouts/ErpLayout';

interface FirmProp {
    id: number;
    name: string;
}

interface Props {
    firm: FirmProp;
    connection: ConnectionProp | null;
    provider_configured?: boolean;
    webhook_url: string;
    app_secret_configured?: boolean;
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
        // The page stays mounted after saving, so the revision is the one of the props, not the first one.
        form.transform((data) => ({ ...data, expected_revision: connection?.revision ?? null }));
        form.post(`/adm/whatsapp/${firmId}`, {
            preserveScroll: true,
            onSuccess: () => {
                form.setData('access_token', '');
                form.setData('verify_token', '');
                showStatus();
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
                hint={
                    connection?.verify_token_unreadable
                        ? whatsappText.hints.verifyTokenUnreadable
                        : whatsappText.setup.verifyTokenHint
                }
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

function ConnectionActions({ firmId, connection, asksMeta }: { firmId: number } & StatusProps) {
    if (!connection || connection.status === 'disconnected') return null;
    return (
        <>
            {asksMeta && <CheckAgain firmId={firmId} />}
            <Disconnect firmId={firmId} />
        </>
    );
}

type StatusProps = { connection: ConnectionProp | null; asksMeta: boolean };

const awaitsRegistration = ({ connection, asksMeta }: StatusProps) =>
    asksMeta && connection?.status === 'error' && connection.last_error_code === 'number_not_registered';

/** The answer to a PIN when its field is gone: the state of the connection changed meanwhile. */
function PinError() {
    const { errors } = usePage<{ errors?: Record<string, string> }>().props;
    if (!errors?.pin) return null;
    return (
        <Notice tone="danger" role="alert" className="mb-4">
            {errors.pin}
        </Notice>
    );
}

function Connection({ firmId, connection, asksMeta }: { firmId: number } & StatusProps) {
    const canRegister = awaitsRegistration({ connection, asksMeta });
    return (
        <Section
            title={whatsappText.check.title}
            actions={<ConnectionActions firmId={firmId} connection={connection} asksMeta={asksMeta} />}
            className="max-w-3xl"
        >
            {!canRegister && <PinError />}
            <ConnectionStatus connection={connection} asksMeta={asksMeta} />
            {connection && canRegister && <RegisterNumber firmId={firmId} connection={connection} />}
            <ConnectionFormView firmId={firmId} connection={connection} />
        </Section>
    );
}

export default function AdmWhatsapp(props: Props) {
    const { firm, connection, provider_configured = true, webhook_url, app_secret_configured = true } = props;
    return (
        <ErpLayout firmName={firm.name} title={whatsappText.admTitle} description={whatsappText.admSubtitle}>
            <Head title={whatsappText.admTitle} />
            <div className="space-y-6">
                <PageFlash errors="none" className="" />
                {!provider_configured && <Notice tone="warning">{whatsappText.hints.providerNotConfigured}</Notice>}
                {!app_secret_configured && <Notice tone="warning">{whatsappText.setup.secretMissing}</Notice>}
                <WebhookAddress url={webhook_url} />
                <TestNumberSteps />
                <SetupSteps />
                <Connection firmId={firm.id} connection={connection} asksMeta={provider_configured} />
            </div>
        </ErpLayout>
    );
}
