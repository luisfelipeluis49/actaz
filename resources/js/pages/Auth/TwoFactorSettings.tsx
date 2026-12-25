import { Form, Head, Link, useForm } from '@inertiajs/react';
import { type FormEvent, useMemo } from 'react';

import { StandaloneShell } from '../../components/erp/StandaloneShell';
import { Button, Card, CardTitle, FormField, Input } from '../../components/ui';
import { securityText } from '../../i18n/security';
import { qrPath } from '../../lib/qr-path.js';

interface Props {
    enabled: boolean;
    pending_secret: string | null;
    pending_uri: string | null;
    recovery_codes: string[] | null;
}

/** A single-password form (start or disable 2FA). */
function PasswordGateForm({
    id,
    label,
    action,
    submitLabel,
    method,
    danger = false,
}: {
    id: string;
    label: string;
    action: string;
    submitLabel: string;
    method: 'post' | 'delete';
    danger?: boolean;
}) {
    const form = useForm({ current_password: '' });

    function onSubmit(e: FormEvent) {
        e.preventDefault();
        form[method](action);
    }

    return (
        <form onSubmit={onSubmit} className="mt-4 space-y-3">
            <FormField id={id} label={label} error={form.errors.current_password}>
                <Input
                    type="password"
                    value={form.data.current_password}
                    onChange={(e) => form.setData('current_password', e.target.value)}
                />
            </FormField>
            <Button type="submit" variant={danger ? 'danger' : 'primary'} disabled={form.processing}>
                {submitLabel}
            </Button>
        </form>
    );
}

/** Black on white in both themes, because many readers do not know a light code on a dark ground. */
function QrCode({ uri }: { uri: string }) {
    const { path, size } = useMemo(() => qrPath(uri), [uri]);
    return (
        <svg
            role="img"
            aria-label={securityText.qrCode}
            viewBox={`0 0 ${size} ${size}`}
            shapeRendering="crispEdges"
            className="size-52 max-w-full shrink-0 rounded-control"
        >
            <path fill="#fff" d={`M0 0h${size}v${size}H0z`} />
            <path fill="#000" d={path} />
        </svg>
    );
}

function SecretDetails({ secret, uri, codes }: { secret: string; uri: string | null; codes: string[] | null }) {
    return (
        <>
            <div className="rounded-control border border-border bg-surface-subtle p-4 text-sm">
                <div className="flex flex-col items-start gap-4 sm:flex-row sm:items-center">
                    {uri && <QrCode uri={uri} />}
                    <div>
                        <p className="text-foreground">{securityText.qrCodeHint}</p>
                        <p id="two-factor-key" className="mt-3 font-medium text-foreground">
                            {securityText.manualKey}
                        </p>
                        <code
                            role="group"
                            aria-labelledby="two-factor-key"
                            className="mt-1 block font-mono text-xs break-all text-foreground"
                        >
                            {secret}
                        </code>
                    </div>
                </div>
            </div>
            {codes && codes.length > 0 && (
                <div className="rounded-control border border-warning bg-warning-subtle p-4 text-sm text-warning-emphasis">
                    <p className="font-medium">Guarde seus códigos de recuperação (uso único):</p>
                    <ul className="mt-2 grid grid-cols-2 gap-1 font-mono text-xs">
                        {codes.map((c) => (
                            <li key={c}>{c}</li>
                        ))}
                    </ul>
                </div>
            )}
        </>
    );
}

function ConfirmForm() {
    const form = useForm({ code: '' });

    function onConfirm(e: FormEvent) {
        e.preventDefault();
        form.post('/seguranca/2fa/confirmar');
    }

    return (
        <form onSubmit={onConfirm} className="space-y-3">
            <FormField id="two-factor-confirm-code" label="Código do aplicativo autenticador" error={form.errors.code}>
                <Input
                    value={form.data.code}
                    onChange={(e) => form.setData('code', e.target.value)}
                    placeholder="000000"
                    className="tabular-nums"
                />
            </FormField>
            <Button type="submit" disabled={form.processing}>
                Confirmar e ativar 2FA
            </Button>
        </form>
    );
}

function TwoFactorSection({ enabled, pending_secret, pending_uri, recovery_codes }: Props) {
    return (
        <Card as="section" className="p-6">
            <CardTitle as="h2">Status: {enabled ? 'Ativo' : 'Desativado'}</CardTitle>
            {!enabled && !pending_secret && (
                <PasswordGateForm
                    id="two-factor-start-password"
                    label="Confirme sua senha atual para iniciar o 2FA"
                    action="/seguranca/2fa/iniciar"
                    method="post"
                    submitLabel="Gerar chave 2FA"
                />
            )}
            {!enabled && pending_secret && (
                <div className="mt-4 space-y-4">
                    <SecretDetails secret={pending_secret} uri={pending_uri} codes={recovery_codes} />
                    <ConfirmForm />
                </div>
            )}
            {enabled && (
                <PasswordGateForm
                    id="two-factor-disable-password"
                    label="Senha atual para desativar o 2FA"
                    action="/seguranca/2fa"
                    method="delete"
                    submitLabel="Desativar 2FA"
                    danger
                />
            )}
        </Card>
    );
}

function ChangePasswordSection() {
    const form = useForm({ current_password: '', new_password: '' });

    function onChangePassword(e: FormEvent) {
        e.preventDefault();
        form.post('/seguranca/senha');
    }

    return (
        <Card as="section" className="p-6">
            <CardTitle as="h2">Alterar senha</CardTitle>
            <form onSubmit={onChangePassword} className="mt-4 space-y-3">
                <FormField id="change-current-password" label="Senha atual" error={form.errors.current_password}>
                    <Input
                        type="password"
                        value={form.data.current_password}
                        onChange={(e) => form.setData('current_password', e.target.value)}
                    />
                </FormField>
                <FormField id="change-new-password" label="Nova senha" error={form.errors.new_password}>
                    <Input
                        type="password"
                        value={form.data.new_password}
                        onChange={(e) => form.setData('new_password', e.target.value)}
                    />
                </FormField>
                <Button type="submit" disabled={form.processing}>
                    Atualizar senha
                </Button>
            </form>
        </Card>
    );
}

function SignOutEverywhereSection() {
    return (
        <Card as="section" className="p-6">
            <CardTitle as="h2">{securityText.signOutEverywhereTitle}</CardTitle>
            <p className="mt-2 text-sm text-foreground-muted">{securityText.signOutEverywhereHint}</p>
            <Form action="/seguranca/sair-de-todos" method="post" className="mt-4">
                {({ processing }) => (
                    <Button type="submit" variant="secondary" disabled={processing}>
                        {securityText.signOutEverywhere}
                    </Button>
                )}
            </Form>
        </Card>
    );
}

export default function TwoFactorSettings(props: Props) {
    return (
        <StandaloneShell>
            <main className="mx-auto max-w-3xl space-y-6 px-4 py-8 pt-16 sm:pt-8">
                <Head title={securityText.twoFactorTitle} />
                <div className="flex flex-wrap items-center justify-between gap-3 sm:pr-40">
                    <h1 className="font-serif text-3xl leading-tight text-foreground">{securityText.twoFactorTitle}</h1>
                    <Link
                        href="/erp"
                        className="ax-focus-ring rounded-control text-sm font-medium text-foreground underline-offset-2 hover:underline"
                    >
                        Voltar ao ERP
                    </Link>
                </div>
                <TwoFactorSection {...props} />
                <ChangePasswordSection />
                <SignOutEverywhereSection />
            </main>
        </StandaloneShell>
    );
}
