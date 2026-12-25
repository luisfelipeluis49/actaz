import { Form, Head, usePage } from '@inertiajs/react';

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

export default function Login() {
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
        </AuthCard>
    );
}
