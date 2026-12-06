import { useForm, router } from '@inertiajs/react';
import ErpLayout from '../../../layouts/ErpLayout';
import { whatsappText } from '../../../i18n/whatsapp';

interface FirmProp {
    id: number;
    name: string;
}

interface ConnectionProp {
    id: number;
    waba_id: string;
    phone_number_id: string;
    display_phone_number: string | null;
    status: 'connected' | 'disconnected' | 'error';
    revision: number;
    configured_at: number | null;
    configured_by_name: string | null;
    last_webhook_at: number | null;
    last_error_code: string | null;
    has_access_token: boolean;
    has_verify_token: boolean;
}

interface Props {
    firm: FirmProp;
    connection: ConnectionProp | null;
    provider_configured?: boolean;
}

function formatTs(ts: number | null): string {
    if (!ts) return '—';
    return new Intl.DateTimeFormat('pt-BR', {
        dateStyle: 'short',
        timeStyle: 'short',
        timeZone: 'America/Sao_Paulo',
    }).format(new Date(ts * 1000));
}

export default function AdmWhatsapp({ firm, connection, provider_configured = true }: Props) {
    const form = useForm({
        waba_id: connection?.waba_id ?? '',
        phone_number_id: connection?.phone_number_id ?? '',
        display_phone_number: connection?.display_phone_number ?? '',
        access_token: '',
        verify_token: '',
        expected_revision: connection?.revision ?? null,
    });

    function handleSubmit(e: React.FormEvent) {
        e.preventDefault();
        form.post(`/adm/whatsapp/${firm.id}`, {
            preserveScroll: true,
            onSuccess: () => {
                form.setData('access_token', '');
                form.setData('verify_token', '');
            },
        });
    }

    function handleDisconnect() {
        router.delete(`/adm/whatsapp/${firm.id}`, { preserveScroll: true });
    }

    const statusLabel = connection
        ? (whatsappText.connectionStatus[connection.status] ?? connection.status)
        : whatsappText.connectionStatus.notConfigured;

    return (
        <ErpLayout firmName={firm.name} title={whatsappText.admTitle}>
            <div className="mx-auto max-w-3xl space-y-6">
                <div>
                    <h1 className="text-2xl font-semibold text-slate-900">{whatsappText.admTitle}</h1>
                    <p className="mt-1 text-sm text-slate-600">{whatsappText.admSubtitle}</p>
                </div>

                {!provider_configured && (
                    <div className="rounded-xl border border-amber-200 bg-amber-50 p-4 text-sm text-amber-900">
                        Provedor WhatsApp não configurado (modo simulado ativo; provider not configured).
                    </div>
                )}

                <div className="rounded-xl border border-slate-200 bg-white p-5 shadow-sm">
                    <div className="flex flex-wrap items-center justify-between gap-3 border-b border-slate-100 pb-4">
                        <div>
                            <span className="text-xs font-medium uppercase tracking-wide text-slate-500">
                                Status da conexão
                            </span>
                            <div className="mt-1 flex items-center gap-2">
                                <span
                                    className={`inline-flex items-center rounded-full px-2.5 py-0.5 text-xs font-medium ${
                                        connection?.status === 'connected'
                                            ? 'bg-emerald-50 text-emerald-700'
                                            : 'bg-slate-100 text-slate-700'
                                    }`}
                                >
                                    {statusLabel}
                                </span>
                                {connection && (
                                    <span className="text-xs text-slate-500">Revisão #{connection.revision}</span>
                                )}
                            </div>
                        </div>

                        {connection && connection.status === 'connected' && (
                            <button
                                type="button"
                                onClick={handleDisconnect}
                                className="rounded-lg border border-rose-200 bg-rose-50 px-3 py-1.5 text-xs font-medium text-rose-700 hover:bg-rose-100"
                            >
                                {whatsappText.actions.disconnect}
                            </button>
                        )}
                    </div>

                    {connection && (
                        <dl className="mt-4 grid grid-cols-1 gap-3 text-xs text-slate-600 sm:grid-cols-2">
                            <div>
                                <dt className="font-medium text-slate-500">{whatsappText.hints.lastWebhook}</dt>
                                <dd className="mt-0.5 text-slate-900">{formatTs(connection.last_webhook_at)}</dd>
                            </div>
                            <div>
                                <dt className="font-medium text-slate-500">{whatsappText.hints.configuredBy}</dt>
                                <dd className="mt-0.5 text-slate-900">
                                    {connection.configured_by_name ?? '—'} em {formatTs(connection.configured_at)}
                                </dd>
                            </div>
                        </dl>
                    )}

                    <p className="mt-4 rounded-lg bg-amber-50 p-3 text-xs text-amber-800">
                        {whatsappText.hints.dedicatedNumber}
                    </p>

                    <form onSubmit={handleSubmit} className="mt-5 space-y-4">
                        <div>
                            <label htmlFor="waba_id" className="block text-sm font-medium text-slate-700">
                                {whatsappText.fields.wabaId}
                            </label>
                            <input
                                id="waba_id"
                                type="text"
                                value={form.data.waba_id}
                                onChange={(e) => form.setData('waba_id', e.target.value)}
                                className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                                required
                            />
                            {form.errors.waba_id && <p className="mt-1 text-xs text-rose-600">{form.errors.waba_id}</p>}
                        </div>

                        <div>
                            <label htmlFor="phone_number_id" className="block text-sm font-medium text-slate-700">
                                {whatsappText.fields.phoneNumberId}
                            </label>
                            <input
                                id="phone_number_id"
                                type="text"
                                value={form.data.phone_number_id}
                                onChange={(e) => form.setData('phone_number_id', e.target.value)}
                                className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                                required
                            />
                            {form.errors.phone_number_id && (
                                <p className="mt-1 text-xs text-rose-600">{form.errors.phone_number_id}</p>
                            )}
                        </div>

                        <div>
                            <label htmlFor="display_phone_number" className="block text-sm font-medium text-slate-700">
                                {whatsappText.fields.displayPhoneNumber}
                            </label>
                            <input
                                id="display_phone_number"
                                type="text"
                                value={form.data.display_phone_number}
                                onChange={(e) => form.setData('display_phone_number', e.target.value)}
                                placeholder="+55 11 99999-9999"
                                className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                            />
                        </div>

                        <div>
                            <label htmlFor="access_token" className="block text-sm font-medium text-slate-700">
                                {whatsappText.fields.accessToken}
                            </label>
                            <input
                                id="access_token"
                                type="password"
                                autoComplete="new-password"
                                value={form.data.access_token}
                                onChange={(e) => form.setData('access_token', e.target.value)}
                                placeholder={connection?.has_access_token ? '•••••••• (salvo)' : ''}
                                className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                            />
                            {form.errors.access_token && (
                                <p className="mt-1 text-xs text-rose-600">{form.errors.access_token}</p>
                            )}
                        </div>

                        <div>
                            <label htmlFor="verify_token" className="block text-sm font-medium text-slate-700">
                                {whatsappText.fields.verifyToken}
                            </label>
                            <input
                                id="verify_token"
                                type="password"
                                autoComplete="new-password"
                                value={form.data.verify_token}
                                onChange={(e) => form.setData('verify_token', e.target.value)}
                                placeholder={connection?.has_verify_token ? '•••••••• (salvo)' : ''}
                                className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                            />
                            {form.errors.verify_token && (
                                <p className="mt-1 text-xs text-rose-600">{form.errors.verify_token}</p>
                            )}
                        </div>

                        {connection && <p className="text-xs text-slate-500">{whatsappText.hints.tokenHidden}</p>}

                        {form.errors.expected_revision && (
                            <p className="text-xs text-rose-600">{form.errors.expected_revision}</p>
                        )}

                        <div className="pt-2">
                            <button
                                type="submit"
                                disabled={form.processing}
                                className="rounded-lg bg-slate-900 px-4 py-2 text-sm font-medium text-white hover:bg-slate-800 disabled:opacity-50"
                            >
                                {whatsappText.actions.save}
                            </button>
                        </div>
                    </form>
                </div>
            </div>
        </ErpLayout>
    );
}
