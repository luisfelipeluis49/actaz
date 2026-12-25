import { Form, Head, Link, usePage } from '@inertiajs/react';

import { AuthCard } from '../../components/erp/StandaloneShell';
import { Button, FormField, Input } from '../../components/ui';
import { ptBR } from '../../i18n/pt-BR';

function RememberMe() {
    return (
        <div className="space-y-1.5">
            <label className="flex items-center gap-2 text-sm text-foreground">
                <input
                    type="checkbox"
                    name="remember"
                    value="true"
                    aria-describedby="remember-hint"
                    className="ax-focus-ring size-4 rounded border-border-strong accent-primary"
                />
                {ptBR.auth.remember}
            </label>
            <p id="remember-hint" className="text-sm text-foreground-muted">
                {ptBR.auth.rememberHint}
            </p>
        </div>
    );
}

/** Clients who type the address of the firm land here while its website is off (ADR 0091). */
function ClientPortalLink() {
    return (
        <p className="mt-6 border-t border-border pt-4 text-center text-sm text-foreground">
            {ptBR.auth.clientQuestion}{' '}
            <a href="/portal/entrar" className="ax-focus-ring rounded-control font-medium underline">
                {ptBR.auth.clientPortal}
            </a>
        </p>
    );
}

export default function Login({ has_portal: hasPortal = false }: { has_portal?: boolean }) {
    const { status } = usePage<{ status?: string | null }>().props;
    return (
        <AuthCard title={ptBR.auth.title} subtitle={ptBR.auth.subtitle}>
            <Head title={`${ptBR.auth.title} — ${ptBR.appName}`}>
                <meta name="robots" content="noindex, nofollow" />
            </Head>
            {status && (
                <p role="status" className="mt-4 text-sm font-medium text-foreground">
                    {status}
                </p>
            )}
            <Form action="/login" method="post" className="mt-6 space-y-4">
                {({ errors, processing }) => (
                    <>
                        <FormField id="email" label={ptBR.auth.email} error={errors.email}>
                            <Input name="email" type="email" required autoComplete="email" />
                        </FormField>
                        <FormField id="password" label={ptBR.auth.password} error={errors.password}>
                            <Input name="password" type="password" required autoComplete="current-password" />
                        </FormField>
                        <RememberMe />
                        <Button type="submit" size="lg" disabled={processing} className="w-full">
                            {ptBR.auth.submit}
                        </Button>
                    </>
                )}
            </Form>
            <p className="mt-4 text-center text-sm">
                <Link href="/esqueci-senha" className="ax-focus-ring rounded-control font-medium underline">
                    {ptBR.auth.forgotPassword}
                </Link>
            </p>
            {hasPortal && <ClientPortalLink />}
        </AuthCard>
    );
}
