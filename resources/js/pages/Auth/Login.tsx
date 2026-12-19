import { Form, Head } from '@inertiajs/react';

import { AuthCard } from '../../components/erp/StandaloneShell';
import { Button, FormField, Input } from '../../components/ui';
import { ptBR } from '../../i18n/pt-BR';

function RememberMe() {
    return (
        <label className="flex items-center gap-2 text-sm text-foreground">
            <input
                type="checkbox"
                name="remember"
                value="true"
                className="ax-focus-ring size-4 rounded border-border-strong accent-primary"
            />
            {ptBR.auth.remember}
        </label>
    );
}

export default function Login() {
    return (
        <AuthCard title={ptBR.auth.title} subtitle={ptBR.auth.subtitle}>
            <Head title={`${ptBR.auth.title} — ${ptBR.appName}`}>
                <meta name="robots" content="noindex, nofollow" />
            </Head>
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
