import { Head, Link, router, useForm } from '@inertiajs/react';
import { type FormEvent, useEffect, useState } from 'react';

import { AuthCard, FormAlert } from '../../components/erp/StandaloneShell';
import { Button, FormField, Input } from '../../components/ui';
import { ptBR } from '../../i18n/pt-BR';
import { readResetLink } from '../../lib/reset-link.js';

const text = ptBR.passwordRecovery;

interface ResetLink {
    token: string;
    email: string;
}

function AskAgain() {
    return (
        <Link href="/esqueci-senha" className="ax-focus-ring rounded-control text-sm font-medium underline">
            {text.askAgain}
        </Link>
    );
}

function LinkRefused({ message }: { message: string }) {
    return (
        <div className="space-y-2">
            <FormAlert>{message}</FormAlert>
            <AskAgain />
        </div>
    );
}

interface NewPasswordFieldProps {
    id: string;
    label: string;
    hint?: string;
    error?: string;
    value: string;
    onChange: (value: string) => void;
}

function NewPasswordField({ value, onChange, ...field }: NewPasswordFieldProps) {
    return (
        <FormField {...field}>
            <Input
                type="password"
                required
                autoComplete="new-password"
                value={value}
                onChange={(e) => onChange(e.target.value)}
            />
        </FormField>
    );
}

function ResetForm({ link }: { link: ResetLink }) {
    const form = useForm({ ...link, password: '', password_confirmation: '' });
    const linkError = form.errors.token ?? form.errors.email;

    function onSubmit(e: FormEvent) {
        e.preventDefault();
        form.post('/redefinir-senha');
    }

    return (
        <form onSubmit={onSubmit} className="mt-6 space-y-4">
            <FormField id="account" label={text.account}>
                <Input type="email" value={link.email} readOnly autoComplete="username" />
            </FormField>
            <NewPasswordField
                id="new-password"
                label={text.newPassword}
                hint={text.newPasswordHint}
                error={form.errors.password}
                value={form.data.password}
                onChange={(value) => form.setData('password', value)}
            />
            <NewPasswordField
                id="confirm-password"
                label={text.confirmPassword}
                error={form.errors.password_confirmation}
                value={form.data.password_confirmation}
                onChange={(value) => form.setData('password_confirmation', value)}
            />
            {linkError && <LinkRefused message={linkError} />}
            <Button type="submit" size="lg" disabled={form.processing} className="w-full">
                {text.resetSubmit}
            </Button>
        </form>
    );
}

/**
 * Keeps the link in memory only: the address bar and the history of the browser lose it at once. The router does it,
 * because it keeps the address of the page itself and would write the link back.
 */
function useResetLink(): ResetLink | null {
    const [link] = useState<ResetLink | null>(() => readResetLink(window.location.hash));
    useEffect(() => {
        if (window.location.hash) {
            router.replace({ url: window.location.pathname, preserveState: true, preserveScroll: true });
        }
    }, []);
    return link;
}

export default function ResetPassword() {
    const link = useResetLink();
    return (
        <AuthCard title={text.resetTitle} subtitle={link ? text.resetSubtitle : undefined}>
            <Head title={`${text.resetTitle} — ${ptBR.appName}`}>
                <meta name="robots" content="noindex, nofollow" />
            </Head>
            {link ? (
                <ResetForm link={link} />
            ) : (
                <div className="mt-4 space-y-4">
                    <p className="text-sm text-foreground">{text.noLink}</p>
                    <AskAgain />
                </div>
            )}
        </AuthCard>
    );
}
