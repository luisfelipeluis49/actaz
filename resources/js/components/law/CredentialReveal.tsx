import { type FormEvent, useEffect, useId, useState } from 'react';

interface Revealed {
    login: string;
    password: string;
    notes: string | null;
}

function xsrfToken() {
    const cookie = document.cookie.split('; ').find((item) => item.startsWith('XSRF-TOKEN='));
    return cookie ? decodeURIComponent(cookie.slice('XSRF-TOKEN='.length)) : '';
}

/**
 * Reveals one court credential on demand (#28). The user confirms their password every time; the server logs the
 * reveal (never the value) and answers with `Cache-Control: no-store`. The value lives only in this component's
 * state and is dropped when it is hidden or unmounted.
 */
export default function CredentialReveal({ credentialId, portalName }: { credentialId: number; portalName: string }) {
    const id = useId();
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
            const body = (await response.json().catch(() => null)) as
                | (Revealed & { errors?: Record<string, string[]> })
                | null;
            if (response.ok && body) {
                setRevealed({ login: body.login, password: body.password, notes: body.notes });
                setPassword('');
            } else if (response.status === 422) {
                setError(body?.errors?.password?.[0] ?? 'Senha incorreta.');
            } else if (response.status === 429) {
                setError('Muitas tentativas. Aguarde um minuto e tente de novo.');
            } else {
                setError('Não foi possível revelar esta credencial.');
            }
        } catch {
            setError('Não foi possível revelar esta credencial.');
        } finally {
            setBusy(false);
        }
    }

    if (revealed) {
        return (
            <div
                className="mt-2 rounded-lg border border-amber-200 bg-amber-50 p-3 text-sm"
                role="region"
                aria-label={`Credencial de ${portalName}`}
            >
                <dl className="grid gap-1 sm:grid-cols-[auto_1fr] sm:gap-x-3">
                    <dt className="font-medium text-slate-700">Login</dt>
                    <dd className="font-mono break-all text-slate-900">{revealed.login}</dd>
                    <dt className="font-medium text-slate-700">Senha</dt>
                    <dd className="font-mono break-all text-slate-900">{revealed.password}</dd>
                    {revealed.notes && (
                        <>
                            <dt className="font-medium text-slate-700">Observações</dt>
                            <dd className="whitespace-pre-line text-slate-900">{revealed.notes}</dd>
                        </>
                    )}
                </dl>
                <button
                    type="button"
                    onClick={hide}
                    className="mt-2 rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs text-slate-700 hover:bg-slate-50 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-slate-900"
                >
                    Ocultar
                </button>
            </div>
        );
    }

    if (!open) {
        return (
            <button
                type="button"
                onClick={() => setOpen(true)}
                className="rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs text-slate-700 hover:bg-slate-50 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-slate-900"
            >
                Revelar
            </button>
        );
    }

    return (
        <form onSubmit={submit} className="mt-2 flex flex-wrap items-end gap-2" noValidate>
            <div>
                <label htmlFor={`${id}-password`} className="mb-1 block text-xs font-medium text-slate-700">
                    Confirme sua senha para revelar
                </label>
                <input
                    id={`${id}-password`}
                    type="password"
                    autoComplete="current-password"
                    value={password}
                    onChange={(event) => setPassword(event.target.value)}
                    aria-invalid={Boolean(error)}
                    aria-describedby={error ? `${id}-error` : undefined}
                    className="rounded-lg border border-slate-300 px-3 py-1.5 text-sm focus:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 aria-[invalid=true]:border-red-500"
                    autoFocus
                />
            </div>
            <button
                type="submit"
                disabled={busy || password === ''}
                className="rounded-lg bg-slate-900 px-3 py-1.5 text-xs font-medium text-white hover:bg-slate-800 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-slate-900 disabled:opacity-50"
            >
                {busy ? 'Verificando…' : 'Revelar'}
            </button>
            <button
                type="button"
                onClick={hide}
                className="rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs text-slate-700 hover:bg-slate-50 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-slate-900"
            >
                Cancelar
            </button>
            {error && (
                <p id={`${id}-error`} role="alert" className="w-full text-xs text-red-600">
                    {error}
                </p>
            )}
        </form>
    );
}
