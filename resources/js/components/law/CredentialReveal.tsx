import { type FormEvent, useEffect, useId, useState } from 'react';

import { Button, Input } from '../ui';

interface Revealed {
    login: string;
    password: string;
    notes: string | null;
}

function xsrfToken() {
    const cookie = document.cookie.split('; ').find((item) => item.startsWith('XSRF-TOKEN='));
    return cookie ? decodeURIComponent(cookie.slice('XSRF-TOKEN='.length)) : '';
}

type RevealResult = { ok: true; revealed: Revealed } | { ok: false; error: string };

async function requestReveal(credentialId: number, password: string): Promise<RevealResult> {
    const response = await fetch(`/erp/juridico/cofre/${credentialId}/revelacao`, {
        method: 'POST',
        headers: {
            Accept: 'application/json',
            'Content-Type': 'application/json',
            'X-Requested-With': 'XMLHttpRequest',
            'X-XSRF-TOKEN': xsrfToken(),
        },
        body: JSON.stringify({ password }),
    });
    const body = (await response.json().catch(() => null)) as (Revealed & { errors?: Record<string, string[]> }) | null;
    if (response.ok && body) {
        return { ok: true, revealed: { login: body.login, password: body.password, notes: body.notes } };
    }
    if (response.status === 422) {
        return { ok: false, error: body?.errors?.password?.[0] ?? 'Senha incorreta.' };
    }
    if (response.status === 429) {
        return { ok: false, error: 'Muitas tentativas. Aguarde um minuto e tente de novo.' };
    }
    return { ok: false, error: 'Não foi possível revelar esta credencial.' };
}

function useCredentialReveal(credentialId: number) {
    const [open, setOpen] = useState(false);
    const [password, setPassword] = useState('');
    const [error, setError] = useState<string | null>(null);
    const [busy, setBusy] = useState(false);
    const [revealed, setRevealed] = useState<Revealed | null>(null);

    useEffect(() => () => setRevealed(null), []);

    const hide = () => {
        setRevealed(null);
        setOpen(false);
        setPassword('');
        setError(null);
    };

    async function submit(event: FormEvent) {
        event.preventDefault();
        setBusy(true);
        setError(null);
        try {
            const result = await requestReveal(credentialId, password);
            if (result.ok) {
                setRevealed(result.revealed);
                setPassword('');
            } else {
                setError(result.error);
            }
        } catch {
            setError('Não foi possível revelar esta credencial.');
        } finally {
            setBusy(false);
        }
    }

    return { open, setOpen, password, setPassword, error, busy, revealed, hide, submit };
}

type RevealState = ReturnType<typeof useCredentialReveal>;

function RevealedPanel({
    revealed,
    portalName,
    onHide,
}: {
    revealed: Revealed;
    portalName: string;
    onHide: () => void;
}) {
    return (
        <div
            className="mt-2 rounded-control border border-warning/40 bg-warning-subtle p-3 text-sm text-foreground"
            role="region"
            aria-label={`Credencial de ${portalName}`}
        >
            <dl className="grid gap-1 sm:grid-cols-[auto_1fr] sm:gap-x-3">
                <dt className="font-medium">Login</dt>
                <dd className="font-mono break-all">{revealed.login}</dd>
                <dt className="font-medium">Senha</dt>
                <dd className="font-mono break-all">{revealed.password}</dd>
                {revealed.notes && (
                    <>
                        <dt className="font-medium">Observações</dt>
                        <dd className="whitespace-pre-line">{revealed.notes}</dd>
                    </>
                )}
            </dl>
            <Button size="sm" variant="secondary" onClick={onHide} className="mt-2">
                Ocultar
            </Button>
        </div>
    );
}

function ConfirmForm({ state }: { state: RevealState }) {
    const id = useId();
    const { error } = state;
    return (
        <form onSubmit={state.submit} className="mt-2 flex flex-wrap items-end gap-2" noValidate>
            <div>
                <label htmlFor={`${id}-password`} className="mb-1 block text-xs font-medium text-foreground">
                    Confirme sua senha para revelar
                </label>
                <Input
                    id={`${id}-password`}
                    type="password"
                    autoComplete="current-password"
                    value={state.password}
                    onChange={(event) => state.setPassword(event.target.value)}
                    aria-invalid={Boolean(error)}
                    aria-describedby={error ? `${id}-error` : undefined}
                    className="h-8 w-auto"
                    autoFocus
                />
            </div>
            <Button type="submit" size="sm" disabled={state.busy || state.password === ''}>
                {state.busy ? 'Verificando…' : 'Revelar'}
            </Button>
            <Button size="sm" variant="secondary" onClick={state.hide}>
                Cancelar
            </Button>
            {error && (
                <p id={`${id}-error`} role="alert" className="w-full text-xs text-danger">
                    {error}
                </p>
            )}
        </form>
    );
}

/**
 * Reveals one court credential on demand (#28). The user confirms their password every time; the server logs the
 * reveal (never the value) and answers with `Cache-Control: no-store`. The value lives only in this component's
 * state and is dropped when it is hidden or unmounted.
 */
export default function CredentialReveal({ credentialId, portalName }: { credentialId: number; portalName: string }) {
    const state = useCredentialReveal(credentialId);
    if (state.revealed) {
        return <RevealedPanel revealed={state.revealed} portalName={portalName} onHide={state.hide} />;
    }
    if (!state.open) {
        return (
            <Button size="sm" variant="secondary" onClick={() => state.setOpen(true)}>
                Revelar
            </Button>
        );
    }
    return <ConfirmForm state={state} />;
}
