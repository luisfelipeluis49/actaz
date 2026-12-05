import { Head, Link, router, useForm, usePage } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';
import ErpLayout from '../../../layouts/ErpLayout';
import { formatFinanceCents } from '../../../i18n/finance-money';
import { paymentChargeText as t } from '../../../i18n/finance';

type Account = { id: number; name: string; kind: string; active: boolean };
type Connection = {
    id: number;
    public_id: string;
    provider: string;
    environment: string;
    status: string;
    account_id: number | null;
    configured_at: string;
    boleto_liberado: boolean;
    boleto_confirmed_on: string | null;
    boleto_confirmation_reference: string | null;
    boleto_settings_verified_on?: string | null;
    boleto_dashboard_verified_on?: string | null;
    boleto_serasa_verified_on?: string | null;
};
type ChargeableTitle = {
    id: number;
    due_on: string;
    outstanding_cents: string;
    status: string;
    contact_id: number | null;
    contact_name: string | null;
};
type Charge = {
    id: number;
    title_id: number;
    kind: 'boleto' | 'pix';
    amount_cents: string;
    due_on: string;
    status: string;
    generic_description: string;
    payment_payload: string | null;
    payment_line: string | null;
};
type InboxError = { id: number; kind: string; error_code: string | null; attempts: number; received_at: string };
type Props = {
    firm: { name: string };
    administrator: boolean;
    connection: Connection | null;
    webhook_url: string | null;
    accounts: Account[];
    titles: ChargeableTitle[];
    selected_title_id: number | null;
    charges: Charge[];
    inbox_errors: InboxError[];
};

const inputClass = 'min-h-12 w-full rounded-md border border-slate-300 px-3 py-2 text-base';
const buttonClass =
    'inline-flex min-h-12 items-center justify-center rounded-md border border-slate-300 px-3 py-2 text-sm font-medium hover:bg-slate-100 disabled:opacity-50';
const datePtBr = (value: string) => {
    const [year, month, day] = value.slice(0, 10).split('-');
    return `${day}/${month}/${year}`;
};

function CopyValue({ label, value }: { label: string; value: string }) {
    const [copied, setCopied] = useState(false);
    async function copy() {
        if (!navigator.clipboard) return;
        await navigator.clipboard.writeText(value);
        setCopied(true);
    }
    return (
        <div className="grid gap-2">
            <code className="break-all">{value}</code>
            <button type="button" className={buttonClass} onClick={copy}>
                {copied ? t.copied : label}
            </button>
            <span aria-live="polite" className="sr-only">
                {copied ? t.copied : ''}
            </span>
        </div>
    );
}

function ChargeForm({ title, connection }: { title: ChargeableTitle; connection: Connection | null }) {
    const form = useForm({ kind: 'pix', amount_brl: '', due_on: title.due_on });
    const errors = form.errors as unknown as Record<string, string | undefined>;
    function submit(event: FormEvent) {
        event.preventDefault();
        form.post(`/erp/financeiro/titulos/${title.id}/cobrancas`);
    }
    return (
        <form onSubmit={submit} className="grid gap-2 sm:grid-cols-3">
            <label className="grid gap-1 text-sm font-medium">
                {t.type}
                <select
                    className={inputClass}
                    value={form.data.kind}
                    onChange={(event) => form.setData('kind', event.target.value)}
                >
                    <option value="pix">PIX</option>
                    <option value="boleto">Boleto</option>
                </select>
            </label>
            <label className="grid gap-1 text-sm font-medium">
                {t.amount}
                <input
                    className={inputClass}
                    inputMode="decimal"
                    value={form.data.amount_brl}
                    onChange={(event) => form.setData('amount_brl', event.target.value)}
                />
            </label>
            <label className="grid gap-1 text-sm font-medium">
                {t.dueDate}
                <input
                    className={inputClass}
                    type="date"
                    value={form.data.due_on}
                    onChange={(event) => form.setData('due_on', event.target.value)}
                    required
                />
            </label>
            {form.errors.kind && (
                <p role="alert" className="text-red-700 sm:col-span-3">
                    {form.errors.kind}
                </p>
            )}
            {errors.document && (
                <p role="alert" className="text-red-700 sm:col-span-3">
                    {errors.document}
                </p>
            )}
            {form.errors.amount_brl && (
                <p role="alert" className="text-red-700 sm:col-span-3">
                    {form.errors.amount_brl}
                </p>
            )}
            <button className={buttonClass} disabled={form.processing || !connection || connection.status !== 'active'}>
                {t.generate}
            </button>
        </form>
    );
}

function PayerDocumentForm({ contactId, name }: { contactId: number; name: string }) {
    const form = useForm({ document_kind: 'cpf', document: '' });
    function submit(event: FormEvent) {
        event.preventDefault();
        form.post(`/erp/financeiro/cobrancas/documentos/${contactId}`, { onSuccess: () => form.reset('document') });
    }
    return (
        <form onSubmit={submit} className="grid gap-2 rounded-md border p-3 sm:grid-cols-[1fr_1fr_2fr_auto]">
            <p className="self-center font-medium">{name}</p>
            <label className="grid gap-1 text-sm font-medium">
                {t.documentType}
                <select
                    className={inputClass}
                    value={form.data.document_kind}
                    onChange={(event) => form.setData('document_kind', event.target.value)}
                >
                    <option value="cpf">CPF</option>
                    <option value="cnpj">CNPJ</option>
                </select>
            </label>
            <label className="grid gap-1 text-sm font-medium">
                {t.encryptedDocument}
                <input
                    className={inputClass}
                    inputMode={form.data.document_kind === 'cnpj' ? 'text' : 'numeric'}
                    autoCapitalize="characters"
                    autoComplete="off"
                    value={form.data.document}
                    onChange={(event) => form.setData('document', event.target.value)}
                    required
                />
                {form.errors.document && (
                    <span role="alert" className="text-red-700">
                        {form.errors.document}
                    </span>
                )}
            </label>
            <button className={`${buttonClass} self-end`} disabled={form.processing}>
                {t.saveDocument}
            </button>
        </form>
    );
}

export default function PaymentCharges({
    firm,
    administrator,
    connection,
    webhook_url,
    accounts,
    titles,
    selected_title_id,
    charges,
    inbox_errors,
}: Props) {
    const { props } = usePage<{ auth?: { permissions?: string[] }; flash?: Record<string, unknown> }>();
    const flash = props.flash;
    const canManage = props.auth?.permissions?.includes('finance.manage') ?? false;
    const flashToast = typeof flash?.toast === 'string' ? flash.toast : null;
    const activeBankAccounts = accounts.filter((account) => account.active && account.kind === 'banco');
    const contactTitles = new Map<number, string>();

    for (const title of titles) {
        if (title.contact_id && title.contact_name) contactTitles.set(title.contact_id, title.contact_name);
    }
    const orderedTitles = selected_title_id
        ? [...titles].sort((a, b) => Number(b.id === selected_title_id) - Number(a.id === selected_title_id))
        : titles;

    const connect = useForm({
        provider: 'asaas',
        environment: 'sandbox',
        api_key: '',
        settlement_account_id: String(activeBankAccounts[0]?.id ?? ''),
    });
    const rotate = useForm({ api_key: '' });
    const settlementAccount = useForm({ settlement_account_id: String(connection?.account_id ?? '') });
    const attestation = useForm({
        provider_confirmed: false,
        provider_on: '',
        provider_reference: '',
        settings_verified: false,
        settings_on: '',
        settings_reference: '',
        dashboard_verified: false,
        dashboard_on: '',
        dashboard_reference: '',
        serasa_verified: false,
        serasa_on: '',
        serasa_reference: '',
    });
    const connectErrors = connect.errors as unknown as Record<string, string | undefined>;
    const attestationErrors = attestation.errors as unknown as Record<string, string | undefined>;

    function submitConnect(event: FormEvent) {
        event.preventDefault();
        connect.transform((data) => ({ ...data, settlement_account_id: Number(data.settlement_account_id) }));
        connect.post('/erp/financeiro/cobrancas/conexao', { onSuccess: () => connect.reset('api_key') });
    }

    function submitRotate(event: FormEvent) {
        event.preventDefault();
        if (connection)
            rotate.put(`/erp/financeiro/cobrancas/conexao/${connection.id}/credenciais`, {
                onSuccess: () => rotate.reset('api_key'),
            });
    }

    function submitAccount(event: FormEvent) {
        event.preventDefault();
        if (!connection) return;
        settlementAccount.transform((data) => ({ settlement_account_id: Number(data.settlement_account_id) }));
        settlementAccount.put(`/erp/financeiro/cobrancas/conexao/${connection.id}/conta`);
    }

    function submitAttestation(event: FormEvent) {
        event.preventDefault();
        attestation.post('/erp/financeiro/cobrancas/liberacao-boleto');
    }

    return (
        <ErpLayout firmName={firm.name} title={t.pageTitle} compact>
            <Head title={`${t.pageTitle} · ActaZ`} />
            <main className="mx-auto grid max-w-7xl gap-6 p-2 sm:p-4">
                <header className="flex flex-wrap items-center justify-between gap-3">
                    <div>
                        <p className="text-sm text-slate-600">{t.finance}</p>
                        <h1 className="text-2xl font-semibold">{t.pageTitle}</h1>
                    </div>
                    <nav aria-label={t.financeNavigation} className="flex flex-wrap gap-2">
                        <Link className={buttonClass} href="/erp/financeiro">
                            {t.financialOverview}
                        </Link>
                        <Link className={buttonClass} href="/erp/financeiro/titulos?kind=receber">
                            {t.receivables}
                        </Link>
                    </nav>
                </header>

                {flashToast && (
                    <p role="status" className="rounded-md bg-emerald-50 p-3 text-emerald-900">
                        {flashToast}
                    </p>
                )}
                {connection?.environment === 'sandbox' && (
                    <p
                        role="status"
                        className="rounded-md border border-amber-300 bg-amber-50 p-4 font-medium text-amber-950"
                    >
                        {t.testBanner}
                    </p>
                )}
                {administrator && (
                    <section
                        aria-labelledby="connection-heading"
                        className="grid gap-4 rounded-lg border bg-white p-4 sm:p-5"
                    >
                        <div>
                            <h2 id="connection-heading" className="text-lg font-semibold">
                                {t.providerConnection}
                            </h2>
                            {connection ? (
                                <p className="mt-1 text-sm text-slate-700">
                                    {connection.provider === 'asaas' ? 'Asaas' : 'Efí'} ·{' '}
                                    {connection.environment === 'sandbox' ? t.testEnvironment : t.production} ·{' '}
                                    {connection.status === 'active' ? t.connected : t.disconnected}
                                </p>
                            ) : (
                                <p className="mt-1 text-sm text-slate-700">{t.noProvider}</p>
                            )}
                        </div>

                        {!connection && (
                            <form onSubmit={submitConnect} className="grid gap-3 sm:grid-cols-2">
                                <label className="grid gap-1 text-sm font-medium">
                                    {t.provider}
                                    <select
                                        className={inputClass}
                                        value={connect.data.provider}
                                        onChange={(event) => connect.setData('provider', event.target.value)}
                                    >
                                        <option value="asaas">Asaas</option>
                                        <option value="efi" disabled>
                                            {t.efiComingSoon}
                                        </option>
                                    </select>
                                </label>
                                <label className="grid gap-1 text-sm font-medium">
                                    {t.environment}
                                    <select
                                        className={inputClass}
                                        value={connect.data.environment}
                                        onChange={(event) => connect.setData('environment', event.target.value)}
                                    >
                                        <option value="sandbox">{t.sandbox}</option>
                                        <option value="producao">{t.production}</option>
                                    </select>
                                </label>
                                <label className="grid gap-1 text-sm font-medium sm:col-span-2">
                                    {t.apiKey}
                                    <input
                                        className={inputClass}
                                        type="password"
                                        autoComplete="new-password"
                                        value={connect.data.api_key}
                                        onChange={(event) => connect.setData('api_key', event.target.value)}
                                        required
                                    />
                                    {connect.errors.api_key && (
                                        <span role="alert" className="text-red-700">
                                            {connect.errors.api_key}
                                        </span>
                                    )}
                                </label>
                                <label className="grid gap-1 text-sm font-medium sm:col-span-2">
                                    {t.bankReceiptAccount}
                                    <select
                                        className={inputClass}
                                        value={connect.data.settlement_account_id}
                                        onChange={(event) =>
                                            connect.setData('settlement_account_id', event.target.value)
                                        }
                                        required
                                    >
                                        <option value="">{t.select}</option>
                                        {activeBankAccounts.map((account) => (
                                            <option key={account.id} value={account.id}>
                                                {account.name}
                                            </option>
                                        ))}
                                    </select>
                                </label>
                                {connectErrors.connection && (
                                    <p role="alert" className="text-red-700 sm:col-span-2">
                                        {connectErrors.connection}
                                    </p>
                                )}
                                <button
                                    className={buttonClass}
                                    disabled={connect.processing || activeBankAccounts.length === 0}
                                >
                                    {t.connectAsaas}
                                </button>
                            </form>
                        )}

                        {connection && (
                            <div className="grid gap-4">
                                <p className="text-sm">
                                    {t.credentials} {datePtBr(connection.configured_at)}. {t.credentialsHidden}
                                </p>
                                <p className="break-all text-sm">
                                    {t.webhookUrl}: <code className="break-all">{webhook_url}</code>
                                </p>
                                <div className="flex flex-wrap gap-2">
                                    <button
                                        className={buttonClass}
                                        type="button"
                                        onClick={() =>
                                            router.post(`/erp/financeiro/cobrancas/conexao/${connection.id}/validacao`)
                                        }
                                    >
                                        {t.validateConnection}
                                    </button>
                                    <button
                                        className={buttonClass}
                                        type="button"
                                        onClick={() =>
                                            router.post(`/erp/financeiro/cobrancas/conexao/${connection.id}/token`)
                                        }
                                    >
                                        {t.regenerateWebhookToken}
                                    </button>
                                    <button
                                        className={buttonClass}
                                        type="button"
                                        onClick={() =>
                                            window.confirm(t.confirmDisconnect) &&
                                            router.post(`/erp/financeiro/cobrancas/conexao/${connection.id}/desconexao`)
                                        }
                                    >
                                        {t.disconnect}
                                    </button>
                                </div>
                                <form onSubmit={submitRotate} className="grid gap-2 sm:grid-cols-[1fr_auto]">
                                    <label className="grid gap-1 text-sm font-medium">
                                        {t.newApiKey}
                                        <input
                                            className={inputClass}
                                            type="password"
                                            autoComplete="new-password"
                                            value={rotate.data.api_key}
                                            onChange={(event) => rotate.setData('api_key', event.target.value)}
                                            required
                                        />
                                    </label>
                                    <button className={`${buttonClass} self-end`} disabled={rotate.processing}>
                                        {t.rotateCredentials}
                                    </button>
                                </form>
                                <form onSubmit={submitAccount} className="grid gap-2 sm:grid-cols-[1fr_auto]">
                                    <label className="grid gap-1 text-sm font-medium">
                                        {t.receiptAccount}
                                        <select
                                            className={inputClass}
                                            value={settlementAccount.data.settlement_account_id}
                                            onChange={(event) =>
                                                settlementAccount.setData('settlement_account_id', event.target.value)
                                            }
                                            required
                                        >
                                            {activeBankAccounts.map((account) => (
                                                <option key={account.id} value={account.id}>
                                                    {account.name}
                                                </option>
                                            ))}
                                        </select>
                                    </label>
                                    <button
                                        className={`${buttonClass} self-end`}
                                        disabled={settlementAccount.processing}
                                    >
                                        {t.saveAccount}
                                    </button>
                                </form>
                            </div>
                        )}
                    </section>
                )}

                {administrator && connection?.status === 'active' && (
                    <section
                        aria-labelledby="boleto-gate-heading"
                        className="grid gap-3 rounded-lg border bg-white p-4 sm:p-5"
                    >
                        <h2 id="boleto-gate-heading" className="text-lg font-semibold">
                            {t.boletoRelease}
                        </h2>
                        <p className="text-sm text-slate-700">
                            {connection.boleto_liberado
                                ? `${t.confirmationRegistered} ${connection.boleto_confirmed_on ? datePtBr(connection.boleto_confirmed_on) : ''}.`
                                : t.boletoBlocked}
                        </p>
                        {!connection.boleto_liberado && (
                            <form onSubmit={submitAttestation} className="grid gap-3 sm:grid-cols-2">
                                <label className="flex items-start gap-2 text-sm sm:col-span-2">
                                    <input
                                        className="mt-1 size-5"
                                        type="checkbox"
                                        checked={attestation.data.provider_confirmed}
                                        onChange={(event) =>
                                            attestation.setData('provider_confirmed', event.target.checked)
                                        }
                                    />
                                    <span>{t.writtenConfirmation}</span>
                                </label>
                                {(
                                    [
                                        ['provider', t.providerEvidence, 'provider_on', 'provider_reference'],
                                        ['settings', t.apiEvidence, 'settings_on', 'settings_reference'],
                                        ['dashboard', t.dashboardEvidence, 'dashboard_on', 'dashboard_reference'],
                                        ['serasa', t.serasaEvidence, 'serasa_on', 'serasa_reference'],
                                    ] as const
                                ).map(([key, label, dateField, referenceField]) => (
                                    <fieldset
                                        key={key}
                                        className="grid gap-2 rounded-md border p-3 sm:col-span-2 sm:grid-cols-2"
                                    >
                                        <legend className="px-1 text-sm font-semibold">{label}</legend>
                                        {key !== 'provider' && (
                                            <label className="flex items-start gap-2 text-sm sm:col-span-2">
                                                <input
                                                    className="mt-1 size-5"
                                                    type="checkbox"
                                                    checked={
                                                        key === 'settings'
                                                            ? attestation.data.settings_verified
                                                            : key === 'dashboard'
                                                              ? attestation.data.dashboard_verified
                                                              : attestation.data.serasa_verified
                                                    }
                                                    onChange={(event) => {
                                                        if (key === 'settings')
                                                            attestation.setData(
                                                                'settings_verified',
                                                                event.target.checked,
                                                            );
                                                        if (key === 'dashboard')
                                                            attestation.setData(
                                                                'dashboard_verified',
                                                                event.target.checked,
                                                            );
                                                        if (key === 'serasa')
                                                            attestation.setData(
                                                                'serasa_verified',
                                                                event.target.checked,
                                                            );
                                                    }}
                                                />
                                                <span>{t.demonstratedDisabled}</span>
                                            </label>
                                        )}
                                        <label className="grid gap-1 text-sm font-medium">
                                            {t.confirmationDate}
                                            <input
                                                className={inputClass}
                                                type="date"
                                                value={attestation.data[dateField]}
                                                onChange={(event) => attestation.setData(dateField, event.target.value)}
                                                required
                                            />
                                        </label>
                                        <label className="grid gap-1 text-sm font-medium">
                                            {t.documentReference}
                                            <input
                                                className={inputClass}
                                                maxLength={120}
                                                value={attestation.data[referenceField]}
                                                onChange={(event) =>
                                                    attestation.setData(referenceField, event.target.value)
                                                }
                                                required
                                            />
                                        </label>
                                    </fieldset>
                                ))}
                                {attestationErrors.attestations && (
                                    <p role="alert" className="text-red-700 sm:col-span-2">
                                        {attestationErrors.attestations}
                                    </p>
                                )}
                                {Object.entries(attestation.errors)
                                    .filter(([key]) => key.endsWith('_reference'))
                                    .map(([key, error]) => (
                                        <p key={key} role="alert" className="text-red-700 sm:col-span-2">
                                            {error}
                                        </p>
                                    ))}
                                <button className={buttonClass} disabled={attestation.processing}>
                                    {t.recordConfirmation}
                                </button>
                            </form>
                        )}
                    </section>
                )}

                {canManage && (
                    <section
                        aria-labelledby="charge-create-heading"
                        className="grid gap-4 rounded-lg border bg-white p-4 sm:p-5"
                    >
                        <div>
                            <h2 id="charge-create-heading" className="text-lg font-semibold">
                                {t.createCharge}
                            </h2>
                            <p className="text-sm text-slate-600">{t.genericDescriptionNotice}</p>
                        </div>
                        {titles.length === 0 ? (
                            <p>{t.noReceivables}</p>
                        ) : (
                            <div className="grid gap-4">
                                {orderedTitles.map((title) => {
                                    const currentCharge = charges.find(
                                        (charge) =>
                                            charge.title_id === title.id &&
                                            [
                                                'criando',
                                                'aguardando_dados',
                                                'pendente',
                                                'confirmado',
                                                'cancelamento_pendente',
                                                'requer_conciliacao',
                                                'erro',
                                            ].includes(charge.status),
                                    );
                                    return (
                                        <article
                                            key={title.id}
                                            className="grid gap-3 rounded-md border p-3 sm:grid-cols-[1fr_2fr]"
                                        >
                                            <div>
                                                <h3 className="font-medium">
                                                    {t.titleNumber} {title.id}
                                                </h3>
                                                <p className="text-sm">
                                                    {title.contact_name ?? t.unnamedContact} · {t.balance}{' '}
                                                    {formatFinanceCents(title.outstanding_cents)}
                                                </p>
                                                <p className="text-sm">
                                                    {t.currentDueDate} {datePtBr(title.due_on)}
                                                </p>
                                            </div>
                                            {currentCharge ? (
                                                <p className="text-sm">
                                                    {t.activeChargeExists} ({currentCharge.kind.toUpperCase()},{' '}
                                                    {t.statusLabels[currentCharge.status] ?? currentCharge.status}).
                                                </p>
                                            ) : (
                                                <ChargeForm title={title} connection={connection} />
                                            )}
                                        </article>
                                    );
                                })}
                            </div>
                        )}
                    </section>
                )}

                {canManage && contactTitles.size > 0 && (
                    <section
                        aria-labelledby="payer-documents-heading"
                        className="grid gap-3 rounded-lg border bg-white p-4 sm:p-5"
                    >
                        <h2 id="payer-documents-heading" className="text-lg font-semibold">
                            {t.payerDocuments}
                        </h2>
                        {[...contactTitles.entries()].map(([contactId, name]) => (
                            <PayerDocumentForm key={contactId} contactId={contactId} name={name} />
                        ))}
                    </section>
                )}

                <section
                    aria-labelledby="charges-list-heading"
                    className="grid gap-3 rounded-lg border bg-white p-4 sm:p-5"
                >
                    <h2 id="charges-list-heading" className="text-lg font-semibold">
                        {t.issuedCharges}
                    </h2>
                    <div
                        role="region"
                        aria-label={t.chargesCaption}
                        tabIndex={0}
                        className="overflow-x-auto focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-blue-700"
                    >
                        <table className="w-full min-w-[760px] border-collapse text-left text-sm">
                            <caption className="sr-only">{t.chargesCaption}</caption>
                            <thead>
                                <tr className="border-b">
                                    <th scope="col" className="p-2">
                                        {t.charge}
                                    </th>
                                    <th scope="col" className="p-2">
                                        {t.title}
                                    </th>
                                    <th scope="col" className="p-2">
                                        {t.value}
                                    </th>
                                    <th scope="col" className="p-2">
                                        {t.dueDate}
                                    </th>
                                    <th scope="col" className="p-2">
                                        {t.status}
                                    </th>
                                    <th scope="col" className="p-2">
                                        {t.payment}
                                    </th>
                                    <th scope="col" className="p-2">
                                        {t.actions}
                                    </th>
                                </tr>
                            </thead>
                            <tbody>
                                {charges.map((charge) => (
                                    <tr key={charge.id} className="border-b align-top">
                                        <th scope="row" className="p-2">
                                            {charge.kind.toUpperCase()} #{charge.id}
                                        </th>
                                        <td className="p-2">
                                            {t.titleNumber} {charge.title_id}
                                        </td>
                                        <td className="p-2">{formatFinanceCents(charge.amount_cents)}</td>
                                        <td className="p-2">{datePtBr(charge.due_on)}</td>
                                        <td className="p-2">{t.statusLabels[charge.status] ?? charge.status}</td>
                                        <td className="max-w-xs p-2">
                                            {charge.payment_payload && charge.kind === 'pix' && (
                                                <CopyValue label={t.copyPix} value={charge.payment_payload} />
                                            )}
                                            {charge.payment_payload && charge.kind === 'boleto' && (
                                                <a
                                                    className="underline"
                                                    href={charge.payment_payload}
                                                    target="_blank"
                                                    rel="noreferrer"
                                                >
                                                    {t.openBoleto}
                                                </a>
                                            )}
                                            {charge.payment_line && charge.kind === 'boleto' && (
                                                <CopyValue label={t.copyBoletoLine} value={charge.payment_line} />
                                            )}
                                        </td>
                                        <td className="p-2">
                                            {canManage &&
                                                [
                                                    'criando',
                                                    'aguardando_dados',
                                                    'pendente',
                                                    'confirmado',
                                                    'erro',
                                                ].includes(charge.status) && (
                                                    <button
                                                        className={buttonClass}
                                                        onClick={() =>
                                                            router.post(
                                                                `/erp/financeiro/cobrancas/${charge.id}/cancelamento`,
                                                            )
                                                        }
                                                    >
                                                        {t.cancel}
                                                    </button>
                                                )}
                                        </td>
                                    </tr>
                                ))}
                                {charges.length === 0 && (
                                    <tr>
                                        <td colSpan={7} className="p-3 text-slate-600">
                                            {t.noCharges}
                                        </td>
                                    </tr>
                                )}
                            </tbody>
                        </table>
                    </div>
                </section>

                {administrator && (
                    <section
                        aria-labelledby="inbox-errors-heading"
                        className="grid gap-3 rounded-lg border bg-white p-4 sm:p-5"
                    >
                        <h2 id="inbox-errors-heading" className="text-lg font-semibold">
                            {t.webhookErrors}
                        </h2>
                        <div
                            role="region"
                            aria-label={t.webhookErrorsCaption}
                            tabIndex={0}
                            className="overflow-x-auto focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-blue-700"
                        >
                            <table className="w-full min-w-[520px] border-collapse text-left text-sm">
                                <caption className="sr-only">{t.webhookErrorsCaption}</caption>
                                <thead>
                                    <tr className="border-b">
                                        <th scope="col" className="p-2">
                                            {t.event}
                                        </th>
                                        <th scope="col" className="p-2">
                                            {t.code}
                                        </th>
                                        <th scope="col" className="p-2">
                                            {t.attempts}
                                        </th>
                                        <th scope="col" className="p-2">
                                            {t.received}
                                        </th>
                                    </tr>
                                </thead>
                                <tbody>
                                    {inbox_errors.map((item) => (
                                        <tr key={item.id} className="border-b">
                                            <th scope="row" className="p-2">
                                                {item.kind === 'webhook' ? t.event : t.charge} #{item.id}
                                            </th>
                                            <td className="p-2">{item.error_code ?? 'erro'}</td>
                                            <td className="p-2">{item.attempts}/8</td>
                                            <td className="p-2">{datePtBr(item.received_at)}</td>
                                        </tr>
                                    ))}
                                    {inbox_errors.length === 0 && (
                                        <tr>
                                            <td colSpan={4} className="p-3 text-slate-600">
                                                {t.noWebhookErrors}
                                            </td>
                                        </tr>
                                    )}
                                </tbody>
                            </table>
                        </div>
                    </section>
                )}
            </main>
        </ErpLayout>
    );
}
