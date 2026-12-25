import { Form, Head, Link, usePage } from '@inertiajs/react';

import { AuthCard } from '../../components/erp/StandaloneShell';
import { Button, FormField, Input } from '../../components/ui';
import { ptBR } from '../../i18n/pt-BR';

const text = ptBR.passwordRecovery;

export default function ForgotPassword() {
    const { status } = usePage<{ status?: string | null }>().props;
    return (
        <AuthCard title={text.requestTitle} subtitle={text.requestSubtitle}>
            <Head title={`${text.requestTitle} — ${ptBR.appName}`}>
                <meta name="robots" content="noindex, nofollow" />
            </Head>
            {status && (
                <p role="status" className="mt-4 text-sm font-medium text-foreground">
                    {status}
                </p>
            )}
            <Form action="/esqueci-senha" method="post" className="mt-6 space-y-4">
                {({ errors, processing }) => (
                    <>
                        <FormField id="email" label={ptBR.auth.email} error={errors.email}>
                            <Input name="email" type="email" required autoComplete="username" />
                        </FormField>
                        <Button type="submit" size="lg" disabled={processing} className="w-full">
                            {text.requestSubmit}
                        </Button>
                    </>
                )}
            </Form>
            <p className="mt-4 text-center text-sm">
                <Link href="/login" className="ax-focus-ring rounded-control font-medium underline">
                    {ptBR.auth.backToLogin}
                </Link>
            </p>
        </AuthCard>
    );
}
