import { Head, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { AuthCard } from '../../components/erp/StandaloneShell';
import { Button, FormField, Input } from '../../components/ui';
import { securityText } from '../../i18n/security';

function useChallengeForm() {
    return useForm({
        code: '',
        recovery_code: '',
    });
}

function ChallengeFields({ form }: { form: ReturnType<typeof useChallengeForm> }) {
    return (
        <>
            <FormField id="code" label="Código do autenticador (TOTP)" error={form.errors.code}>
                <Input
                    inputMode="numeric"
                    autoComplete="one-time-code"
                    value={form.data.code}
                    onChange={(e) => form.setData('code', e.target.value)}
                    placeholder="000000"
                    className="tabular-nums"
                />
            </FormField>
            <FormField id="recovery_code" label="Ou código de recuperação">
                <Input
                    value={form.data.recovery_code}
                    onChange={(e) => form.setData('recovery_code', e.target.value)}
                    placeholder="XXXX-XXXX"
                />
            </FormField>
        </>
    );
}

export default function TwoFactorChallenge() {
    const form = useChallengeForm();

    function submit(e: FormEvent) {
        e.preventDefault();
        form.post('/login/2fa');
    }

    return (
        <AuthCard
            title={securityText.twoFactorChallengeTitle}
            subtitle="Informe o código de 6 dígitos do seu aplicativo autenticador ou um código de recuperação de uso único."
        >
            <Head title={securityText.twoFactorChallengeTitle} />
            <form onSubmit={submit} className="mt-5 space-y-4">
                <ChallengeFields form={form} />
                <Button type="submit" disabled={form.processing} className="w-full">
                    Verificar e entrar
                </Button>
            </form>
        </AuthCard>
    );
}
