import { Head, Link, router, useForm, usePage } from '@inertiajs/react';
import { cloneElement, isValidElement, useEffect, useRef, useState, type FormEvent, type ReactNode } from 'react';
import ErpLayout from '../../../layouts/ErpLayout';
import { financeText, financeTitleText as titlesText } from '../../../i18n/finance';
import { formatFinanceCents } from '../../../i18n/finance-money';
import { collectionText as collection } from '../../../i18n/finance-collection';
import {
    canSubmitSettlement,
    pendingSettlementPreview,
    settlePreviewResult,
} from '../../../lib/settlement-preview-state.js';

type Account = { id: number; name: string; active: boolean };
type Category = { id: number; name: string; nature: string; active: boolean };
type FinanceTitle = {
    id: number;
    kind: 'pagar' | 'receber';
    category_id: number;
    category_name: string;
    default_account_id: number | null;
    description: string;
    document_number: string | null;
    issued_on: string;
    due_on: string;
    competence_month: string;
    amount_cents: string;
    paid_cents: string;
    outstanding_cents: string;
    status: string;
    overdue: boolean;
    installment_index: number | null;
    installment_total: number | null;
    contact_name: string | null;
    contact_email_available: boolean;
    contact_phone_available: boolean;
    case_reference: string | null;
};
type ChargeConfig = {
    title_id: number;
    multa_bps: number;
    encargos_mode: string;
    contratual_monthly_bps: number | null;
};
type Reminder = {
    id: number;
    title_id: number;
    offset_days: number;
    channel: string;
    timezone: string;
    scheduled_at: string;
    status: string;
};
type ChargePreview = {
    title_id: number;
    principal_cents: string;
    correction_cents: string;
    interest_cents: string;
    multa_cents: string;
    extra_cents: string;
    error: string | null;
};
type Settlement = {
    id: number;
    title_id: number;
    entry_id: number;
    principal_cents: string;
    acrescimo_cents: string;
    desconto_cents: string;
    paid_on: string;
    reversed: boolean;
};
type Props = {
    firm: { name: string };
    kind: 'pagar' | 'receber';
    filters: {
        status: string | null;
        overdue: boolean | null;
        due_from: string | null;
        due_until: string | null;
        category_id: number | null;
        contact_id: number | null;
    };
    accounts: Account[];
    categories: Category[];
    titles: FinanceTitle[];
    settlements: Settlement[];
    charge_settings: ChargeConfig[];
    reminders: Reminder[];
    charge_previews: ChargePreview[];
    preview_date: string;
    collection_note: string;
    totals: { open_cents: string; overdue_cents: string; paid_period_cents: string };
};

const inputClass = 'w-full min-h-12 rounded-md border border-slate-300 px-3 py-2 text-base';
const buttonClass =
    'inline-flex min-h-12 items-center justify-center rounded-md border border-slate-300 px-3 py-2 text-sm font-medium hover:bg-slate-100 disabled:opacity-50';
const money = formatFinanceCents;
const datePtBr = (value: string) => {
    const [year, month, day] = value.split('-');
    return `${day}/${month}/${year}`;
};
const centsInput = (value: string) => {
    const cents = BigInt(value);
    const sign = cents < 0n ? '-' : '';
    const absolute = cents < 0n ? -cents : cents;
    return `${sign}${absolute / 100n},${(absolute % 100n).toString().padStart(2, '0')}`;
};
const parseBrlCents = (value: string): string | null => {
    const clean = value.replaceAll('.', '').trim();
    if (!/^\d+(,\d{0,2})?$/.test(clean)) return null;
    const [reais, centavos = ''] = clean.split(',');
    return (BigInt(reais) * 100n + BigInt(centavos.padEnd(2, '0') || '0')).toString();
};

function Field({ label, error, children }: { label: string; error?: string; children: ReactNode }) {
    const fallbackId = label
        .normalize('NFD')
        .replace(/[\u0300-\u036f]/g, '')
        .toLowerCase()
        .replace(/[^a-z0-9]+/g, '-');
    const id = isValidElement<{ id?: string }>(children) ? (children.props.id ?? fallbackId) : fallbackId;
    const errorId = `${id}-error`;
    const control = isValidElement<{ id?: string; 'aria-describedby'?: string; 'aria-invalid'?: boolean }>(children)
        ? cloneElement(children, {
              id,
              'aria-describedby': error ? errorId : undefined,
              'aria-invalid': error ? true : undefined,
          })
        : children;
    return (
        <div className="grid gap-1">
            <label htmlFor={id} className="text-sm font-medium">
                {label}
            </label>
            {control}
            {error && (
                <p id={errorId} role="alert" className="text-sm text-red-700">
                    {error}
                </p>
            )}
        </div>
    );
}

function SettlementActions({
    title,
    accounts,
    settlements,
    chargeConfig,
    reminders,
    chargePreview,
    previewDate,
    canManage,
}: {
    title: FinanceTitle;
    accounts: Account[];
    settlements: Settlement[];
    chargeConfig?: ChargeConfig;
    reminders: Reminder[];
    chargePreview?: ChargePreview;
    previewDate: string;
    canManage: boolean;
}) {
    const current = settlements.filter((item) => item.title_id === title.id);
    const settle = useForm({
        account_id: String(title.default_account_id ?? accounts.find((a) => a.active)?.id ?? ''),
        principal_brl: title.kind === 'receber' ? centsInput(title.outstanding_cents) : '',
        acrescimo_brl: chargePreview?.error ? '' : chargePreview ? centsInput(chargePreview.extra_cents) : '0,00',
        desconto_brl: '0,00',
        paid_on: previewDate,
    });
    const [preview, setPreview] = useState<ChargePreview | undefined>(chargePreview);
    const [previewPending, setPreviewPending] = useState(canManage && title.kind === 'receber');
    const [previewError, setPreviewError] = useState<string | null>(chargePreview?.error ?? null);
    const manualExtraOverride = useRef(false);
    const cancel = useForm({ reason: '' });
    const existingReminders = reminders.filter((reminder) => reminder.title_id === title.id);
    const reminderOffsets = [...new Set(existingReminders.map((reminder) => reminder.offset_days))].sort(
        (a, b) => a - b,
    );
    const reminderChannels = [...new Set(existingReminders.map((reminder) => reminder.channel))];
    const reminderForm = useForm({
        offsets_text: reminderOffsets.length ? reminderOffsets.join(', ') : '-2, 3, 7, 15, 30',
        timezone: existingReminders[0]?.timezone ?? 'America/Sao_Paulo',
        channels: reminderChannels.length
            ? reminderChannels
            : title.contact_email_available
              ? ['email']
              : title.contact_phone_available
                ? ['whatsapp']
                : ['email'],
    });
    const chargesForm = useForm({
        multa_bps: String(chargeConfig?.multa_bps ?? 0),
        encargos_mode: chargeConfig?.encargos_mode ?? 'legal',
        contratual_monthly_bps:
            chargeConfig?.contratual_monthly_bps === null || chargeConfig?.contratual_monthly_bps === undefined
                ? ''
                : String(chargeConfig.contratual_monthly_bps),
        confirm_warning: false,
    });
    useEffect(() => {
        if (!canManage || title.kind !== 'receber') return;
        const principal = parseBrlCents(settle.data.principal_brl);
        if (!principal || !settle.data.paid_on) {
            setPreview(undefined);
            setPreviewError(null);
            setPreviewPending(false);
            return;
        }
        const controller = new AbortController();
        const pending = pendingSettlementPreview();
        manualExtraOverride.current = false;
        setPreview(undefined);
        setPreviewPending(pending.pending);
        setPreviewError(pending.error);
        settle.setData('acrescimo_brl', pending.extraBrl);
        fetch(
            `/erp/financeiro/titulos/${title.id}/encargos?principal_cents=${principal}&paid_on=${encodeURIComponent(settle.data.paid_on)}`,
            {
                credentials: 'same-origin',
                headers: { Accept: 'application/json' },
                signal: controller.signal,
            },
        )
            .then(async (response) => {
                if (!response.ok) throw new Error('preview');
                const calculated = (await response.json()) as ChargePreview;
                setPreview(calculated);
                const result = settlePreviewResult({
                    currentExtraBrl: settle.data.acrescimo_brl,
                    previewExtraBrl: calculated.error ? '' : centsInput(calculated.extra_cents),
                    previewError: calculated.error,
                    manualOverride: manualExtraOverride.current,
                });
                settle.setData('acrescimo_brl', result.extraBrl);
                setPreviewError(result.error);
                setPreviewPending(result.pending);
            })
            .catch((error: unknown) => {
                if (error instanceof DOMException && error.name === 'AbortError') return;
                const result = settlePreviewResult({
                    currentExtraBrl: '',
                    previewExtraBrl: '',
                    previewError: 'Não foi possível calcular os encargos.',
                    manualOverride: false,
                });
                setPreview(undefined);
                settle.setData('acrescimo_brl', result.extraBrl);
                setPreviewError(result.error);
                setPreviewPending(result.pending);
            });
        return () => controller.abort();
    }, [canManage, title.id, title.kind, settle.data.principal_brl, settle.data.paid_on]);
    function changePreviewInput(field: 'principal_brl' | 'paid_on', value: string) {
        const pending = pendingSettlementPreview();
        manualExtraOverride.current = false;
        setPreview(undefined);
        setPreviewPending(pending.pending);
        setPreviewError(pending.error);
        settle.setData('acrescimo_brl', pending.extraBrl);
        settle.setData(field, value);
    }
    const hasActiveSettlement = current.some((item) => !item.reversed);
    function submitSettlement(event: FormEvent) {
        event.preventDefault();
        if (!canSubmitSettlement(settle.processing, previewPending)) return;
        settle.post(`/erp/financeiro/titulos/${title.id}/baixas`);
    }
    function submitCancel(event: FormEvent) {
        event.preventDefault();
        cancel.post(`/erp/financeiro/titulos/${title.id}/cancelamentos`);
    }
    function submitCharges(event: FormEvent) {
        event.preventDefault();
        chargesForm.transform((data) => ({
            ...data,
            multa_bps: Number(data.multa_bps),
            contratual_monthly_bps: data.encargos_mode === 'contratual' ? Number(data.contratual_monthly_bps) : null,
        }));
        chargesForm.post(`/erp/financeiro/titulos/${title.id}/encargos`);
    }
    function submitReminders(event: FormEvent) {
        event.preventDefault();
        const offsets = reminderForm.data.offsets_text
            .split(',')
            .map((value) => value.trim())
            .filter(Boolean)
            .map(Number);
        reminderForm.transform((data) => ({ offsets, channels: data.channels, timezone: data.timezone }));
        reminderForm.post(`/erp/financeiro/titulos/${title.id}/lembretes`);
    }
    return (
        <div className="grid min-w-[250px] gap-3">
            {current.map((item) => (
                <div key={item.id} className="rounded-md bg-slate-50 p-3 text-xs">
                    <p>
                        {titlesText.settlementOn} {datePtBr(item.paid_on)}: {money(item.principal_cents)}{' '}
                        {titlesText.principal}
                    </p>
                    <p>
                        {titlesText.increase} {money(item.acrescimo_cents)} · {titlesText.discount}{' '}
                        {money(item.desconto_cents)} · {item.reversed ? titlesText.reversed : titlesText.active}
                    </p>
                    {canManage && !item.reversed && (
                        <button
                            className={`${buttonClass} mt-2`}
                            type="button"
                            onClick={() => router.post(`/erp/financeiro/baixas/${item.id}/estornos`)}
                        >
                            {titlesText.undoSettlement}
                        </button>
                    )}
                </div>
            ))}
            {canManage && title.kind === 'receber' && (title.status === 'aberto' || title.status === 'parcial') && (
                <Link className={buttonClass} href={`/erp/financeiro/cobrancas?title_id=${title.id}`}>
                    {titlesText.generateCharge}
                </Link>
            )}
            {canManage && (title.status === 'aberto' || title.status === 'parcial') && (
                <form onSubmit={submitSettlement} className="grid gap-2 rounded-md border border-slate-200 p-3">
                    <label className="text-xs font-medium" htmlFor={`account-${title.id}`}>
                        {titlesText.activeAccount}
                    </label>
                    <select
                        id={`account-${title.id}`}
                        className={inputClass}
                        value={settle.data.account_id}
                        onChange={(e) => settle.setData('account_id', e.target.value)}
                    >
                        {accounts
                            .filter((account) => account.active)
                            .map((account) => (
                                <option key={account.id} value={account.id}>
                                    {account.name}
                                </option>
                            ))}
                    </select>
                    <label className="text-xs font-medium" htmlFor={`principal-${title.id}`}>
                        {titlesText.principalBrl}
                    </label>
                    <input
                        id={`principal-${title.id}`}
                        className={inputClass}
                        inputMode="decimal"
                        value={settle.data.principal_brl}
                        onChange={(e) => changePreviewInput('principal_brl', e.target.value)}
                        required
                        aria-describedby={settle.errors.principal_brl ? `principal-error-${title.id}` : undefined}
                    />
                    {settle.errors.principal_brl && (
                        <p id={`principal-error-${title.id}`} role="alert" className="text-xs text-red-700">
                            {settle.errors.principal_brl}
                        </p>
                    )}
                    <label className="text-xs font-medium" htmlFor={`extra-${title.id}`}>
                        {titlesText.increaseBrl}
                    </label>
                    <input
                        id={`extra-${title.id}`}
                        className={inputClass}
                        inputMode="decimal"
                        value={settle.data.acrescimo_brl}
                        disabled={previewPending}
                        onChange={(e) => {
                            manualExtraOverride.current = true;
                            settle.setData('acrescimo_brl', e.target.value);
                        }}
                    />
                    {title.kind === 'receber' && (previewPending || previewError || preview) && (
                        <div className="rounded-md bg-slate-50 p-3 text-xs" aria-live="polite">
                            <p className="font-semibold">{collection.calculated}</p>
                            {previewPending ? (
                                <p className="mt-1">{collection.previewPending}</p>
                            ) : previewError ? (
                                <>
                                    <p className="mt-1 text-amber-800">{previewError}</p>
                                    <p className="mt-1">{collection.missingChargeEstimate}</p>
                                </>
                            ) : (
                                <>
                                    <p className="mt-1">
                                        {collection.correction}: {money(preview?.correction_cents ?? '0')} ·{' '}
                                        {collection.interest}: {money(preview?.interest_cents ?? '0')} ·{' '}
                                        {collection.multa}: {money(preview?.multa_cents ?? '0')}
                                    </p>
                                    <p className="mt-1">
                                        {collection.suggestedExtra}: {money(preview?.extra_cents ?? '0')}. Edite ou
                                        informe zero se decidir não cobrar.
                                    </p>
                                </>
                            )}
                        </div>
                    )}
                    <label className="text-xs font-medium" htmlFor={`discount-${title.id}`}>
                        {titlesText.discountBrl}
                    </label>
                    <input
                        id={`discount-${title.id}`}
                        className={inputClass}
                        inputMode="decimal"
                        value={settle.data.desconto_brl}
                        onChange={(e) => settle.setData('desconto_brl', e.target.value)}
                    />
                    <label className="text-xs font-medium" htmlFor={`paid-on-${title.id}`}>
                        {titlesText.paidOn}
                    </label>
                    <input
                        id={`paid-on-${title.id}`}
                        type="date"
                        className={inputClass}
                        value={settle.data.paid_on}
                        onChange={(e) => changePreviewInput('paid_on', e.target.value)}
                        required
                    />
                    <button
                        className={buttonClass}
                        disabled={
                            !canSubmitSettlement(settle.processing, previewPending) ||
                            !accounts.some((account) => account.active)
                        }
                    >
                        {titlesText.registerSettlement}
                    </button>
                </form>
            )}
            {canManage && title.status !== 'cancelado' && !hasActiveSettlement && (
                <form onSubmit={submitCancel} className="grid gap-2 rounded-md border border-slate-200 p-3">
                    <label className="text-xs font-medium" htmlFor={`reason-${title.id}`}>
                        {titlesText.cancelReason}
                    </label>
                    <input
                        id={`reason-${title.id}`}
                        className={inputClass}
                        maxLength={160}
                        value={cancel.data.reason}
                        onChange={(e) => cancel.setData('reason', e.target.value)}
                        required
                    />
                    {cancel.errors.reason && (
                        <p role="alert" className="text-xs text-red-700">
                            {cancel.errors.reason}
                        </p>
                    )}
                    <button className={buttonClass} disabled={cancel.processing}>
                        {titlesText.cancelTitle}
                    </button>
                </form>
            )}
            {canManage && title.kind === 'receber' && (
                <div className="grid gap-3 rounded-md border border-slate-200 p-3">
                    <form
                        onSubmit={submitCharges}
                        aria-label={`${collection.chargeSettings} do título ${title.id}`}
                        className="grid gap-2"
                    >
                        <h3 className="text-sm font-semibold">{collection.chargeSettings}</h3>
                        <label className="grid gap-1 text-xs font-medium">
                            {collection.multa}
                            <input
                                className={inputClass}
                                type="number"
                                min="0"
                                max="10000"
                                step="1"
                                value={chargesForm.data.multa_bps}
                                onChange={(e) => chargesForm.setData('multa_bps', e.target.value)}
                            />
                        </label>
                        <p className="text-xs text-slate-600">{collection.multaSuggestion}</p>
                        <label className="grid gap-1 text-xs font-medium">
                            {collection.charges}
                            <select
                                className={inputClass}
                                value={chargesForm.data.encargos_mode}
                                onChange={(e) => chargesForm.setData('encargos_mode', e.target.value)}
                            >
                                <option value="legal">{collection.legalCharges}</option>
                                <option value="contratual">{collection.contractualCharges}</option>
                                <option value="nenhum">{collection.noCharges}</option>
                            </select>
                        </label>
                        {chargesForm.data.encargos_mode === 'contratual' && (
                            <label className="grid gap-1 text-xs font-medium">
                                {collection.monthlyInterest}
                                <input
                                    className={inputClass}
                                    type="number"
                                    min="0"
                                    max="10000"
                                    step="1"
                                    required
                                    value={chargesForm.data.contratual_monthly_bps}
                                    onChange={(e) => chargesForm.setData('contratual_monthly_bps', e.target.value)}
                                />
                            </label>
                        )}
                        {Number(chargesForm.data.multa_bps) > 1000 && (
                            <label className="flex items-start gap-2 text-xs">
                                <input
                                    type="checkbox"
                                    checked={chargesForm.data.confirm_warning}
                                    onChange={(e) => chargesForm.setData('confirm_warning', e.target.checked)}
                                />
                                <span>{collection.warningConfirm}</span>
                            </label>
                        )}
                        <button className={buttonClass} disabled={chargesForm.processing}>
                            {collection.saveCharges}
                        </button>
                    </form>
                    <form
                        onSubmit={submitReminders}
                        aria-label={`${collection.reminders} do título ${title.id}`}
                        className="grid gap-2 border-t border-slate-200 pt-3"
                    >
                        <h3 className="text-sm font-semibold">{collection.reminders}</h3>
                        <label className="grid gap-1 text-xs font-medium">
                            {collection.offsets}
                            <input
                                className={inputClass}
                                value={reminderForm.data.offsets_text}
                                onChange={(e) => reminderForm.setData('offsets_text', e.target.value)}
                                aria-describedby={`reminder-help-${title.id}`}
                            />
                        </label>
                        <label className="grid gap-1 text-xs font-medium">
                            {collection.timezone}
                            <input
                                className={inputClass}
                                required
                                value={reminderForm.data.timezone}
                                onChange={(e) => reminderForm.setData('timezone', e.target.value)}
                                aria-describedby={`reminder-help-${title.id}`}
                            />
                        </label>
                        <p id={`reminder-help-${title.id}`} className="text-xs text-slate-600">
                            Até cinco datas, no fuso do cliente. O envio será preparado para 09:00 em dia útil nacional.
                        </p>
                        {(['email', 'whatsapp'] as const).map((channel) => (
                            <label className="flex items-start gap-2 text-xs" key={channel}>
                                <input
                                    type="checkbox"
                                    checked={reminderForm.data.channels.includes(channel)}
                                    onChange={(e) =>
                                        reminderForm.setData(
                                            'channels',
                                            e.target.checked
                                                ? [...new Set([...reminderForm.data.channels, channel])]
                                                : reminderForm.data.channels.filter((value) => value !== channel),
                                        )
                                    }
                                />
                                <span>{channel === 'email' ? collection.email : collection.whatsapp}</span>
                            </label>
                        ))}
                        {!title.contact_email_available && !title.contact_phone_available && (
                            <p className="text-xs text-amber-900">{collection.noContactChannel}</p>
                        )}
                        {existingReminders.some((reminder) => reminder.status === 'sem_destinatario') && (
                            <p className="text-xs text-amber-900" role="status">
                                {collection.noRecipient}:{' '}
                                {existingReminders
                                    .filter((reminder) => reminder.status === 'sem_destinatario')
                                    .map((reminder) => `${reminder.offset_days}d ${reminder.channel}`)
                                    .join(', ')}
                            </p>
                        )}
                        <button className={buttonClass} disabled={reminderForm.processing}>
                            {collection.saveReminders}
                        </button>
                    </form>
                </div>
            )}
        </div>
    );
}

export default function FinanceTitles({
    firm,
    kind,
    filters,
    accounts,
    categories,
    titles,
    settlements,
    charge_settings,
    reminders,
    charge_previews,
    preview_date,
    collection_note,
    totals,
}: Props) {
    const { props } = usePage<{ auth?: { permissions?: string[] } }>();
    const canManage = props.auth?.permissions?.includes('finance.manage') ?? false;
    const form = useForm({
        kind,
        category_id: '',
        default_account_id: '',
        contact_id: '',
        legal_case_id: '',
        description: '',
        document_number: '',
        issued_on: '',
        due_on: '',
        competence_month: '',
        amount_brl: '',
        installments: '1',
    });
    const visibleCategories = categories.filter(
        (category) => category.active && category.nature === (kind === 'receber' ? 'receita' : 'despesa'),
    );
    const query = new URLSearchParams({ kind });
    for (const [key, value] of Object.entries(filters)) if (value !== null) query.set(key, String(value));
    function submit(event: FormEvent) {
        event.preventDefault();
        form.transform((data) => ({
            ...data,
            category_id: Number(data.category_id),
            default_account_id: data.default_account_id ? Number(data.default_account_id) : null,
            contact_id: data.contact_id ? Number(data.contact_id) : null,
            legal_case_id: data.legal_case_id ? Number(data.legal_case_id) : null,
            installments: Number(data.installments),
        }));
        form.post('/erp/financeiro/titulos');
    }
    const title = kind === 'pagar' ? titlesText.payables : titlesText.receivables;
    return (
        <ErpLayout firmName={firm.name} title={title} compact>
            <Head title={`${title} · ActaZ`} />
            <div className="mx-auto max-w-7xl space-y-6 p-2 sm:p-4">
                <header className="flex flex-wrap items-center justify-between gap-3">
                    <div>
                        <p className="text-sm text-slate-600">{financeText.title}</p>
                        <h1 className="text-2xl font-semibold">{title}</h1>
                    </div>
                    <nav aria-label={titlesText.titleAccounts} className="flex flex-wrap gap-2">
                        <Link
                            className={buttonClass}
                            href="/erp/financeiro/titulos?kind=pagar"
                            aria-current={kind === 'pagar' ? 'page' : undefined}
                        >
                            {titlesText.payables}
                        </Link>
                        <Link
                            className={buttonClass}
                            href="/erp/financeiro/titulos?kind=receber"
                            aria-current={kind === 'receber' ? 'page' : undefined}
                        >
                            {titlesText.receivables}
                        </Link>
                        <Link className={buttonClass} href="/erp/financeiro">
                            {titlesText.financialOverview}
                        </Link>
                        <Link className={buttonClass} href="/erp/financeiro/fluxo-de-caixa">
                            {collection.cashFlow}
                        </Link>
                        <Link className={buttonClass} href="/erp/financeiro/inadimplencia">
                            {collection.aging}
                        </Link>
                        <Link className={buttonClass} href="/erp/financeiro/indices">
                            {collection.indices}
                        </Link>
                        <a className={buttonClass} href={`/erp/financeiro/titulos.csv?${query.toString()}`}>
                            {financeText.exportCsv}
                        </a>
                    </nav>
                </header>
                {kind === 'receber' && (
                    <p className="rounded-lg border border-amber-300 bg-amber-50 p-4 text-sm">
                        {collection_note || collection.notice}
                    </p>
                )}
                <section aria-label={titlesText.periodTotals} className="grid gap-3 sm:grid-cols-3">
                    <div className="rounded-lg border p-4">
                        <p className="text-sm text-slate-600">{titlesText.open}</p>
                        <p className="text-xl font-semibold">{money(totals.open_cents)}</p>
                    </div>
                    <div className="rounded-lg border p-4">
                        <p className="text-sm text-slate-600">{titlesText.overdue}</p>
                        <p className="text-xl font-semibold">{money(totals.overdue_cents)}</p>
                    </div>
                    <div className="rounded-lg border p-4">
                        <p className="text-sm text-slate-600">{titlesText.paidThisMonth}</p>
                        <p className="text-xl font-semibold">{money(totals.paid_period_cents)}</p>
                    </div>
                </section>
                <form
                    method="get"
                    action="/erp/financeiro/titulos"
                    className="grid gap-3 rounded-lg border bg-white p-4 sm:grid-cols-2 lg:grid-cols-6"
                >
                    <input type="hidden" name="kind" value={kind} />
                    <Field label={titlesText.status}>
                        <select id="status" className={inputClass} name="status" defaultValue={filters.status ?? ''}>
                            <option value="">{titlesText.allStatuses}</option>
                            <option value="aberto">{titlesText.statusOpen}</option>
                            <option value="parcial">{titlesText.statusPartial}</option>
                            <option value="quitado">{titlesText.statusPaid}</option>
                            <option value="cancelado">{titlesText.statusCancelled}</option>
                        </select>
                    </Field>
                    <Field label={titlesText.dueFrom}>
                        <input
                            id="due-from"
                            className={inputClass}
                            name="due_from"
                            type="date"
                            defaultValue={filters.due_from ?? ''}
                        />
                    </Field>
                    <Field label={titlesText.dueUntil}>
                        <input
                            id="due-until"
                            className={inputClass}
                            name="due_until"
                            type="date"
                            defaultValue={filters.due_until ?? ''}
                        />
                    </Field>
                    <Field label={titlesText.category}>
                        <select
                            id="category-filter"
                            className={inputClass}
                            name="category_id"
                            defaultValue={filters.category_id ?? ''}
                        >
                            <option value="">{titlesText.allCategories}</option>
                            {visibleCategories.map((category) => (
                                <option key={category.id} value={category.id}>
                                    {category.name}
                                </option>
                            ))}
                        </select>
                    </Field>
                    <Field label={titlesText.contactId}>
                        <input
                            id="contact-filter"
                            className={inputClass}
                            name="contact_id"
                            type="number"
                            min="1"
                            defaultValue={filters.contact_id ?? ''}
                        />
                    </Field>
                    <label className="flex items-center gap-2 self-end pb-2 text-sm">
                        <input type="checkbox" name="overdue" value="true" defaultChecked={filters.overdue === true} />
                        {titlesText.onlyOverdue}
                    </label>
                    <button className={`${buttonClass} sm:col-span-2 lg:col-span-6`}>{titlesText.applyFilters}</button>
                </form>
                {canManage && (
                    <section aria-labelledby="new-title" className="rounded-lg border bg-white p-4 sm:p-5">
                        <h2 id="new-title" className="text-lg font-semibold">
                            {titlesText.newTitle}
                        </h2>
                        <form onSubmit={submit} className="mt-4 grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
                            <Field label={titlesText.category} error={form.errors.category_id}>
                                <select
                                    id="categoria"
                                    className={inputClass}
                                    value={form.data.category_id}
                                    onChange={(e) => form.setData('category_id', e.target.value)}
                                    required
                                >
                                    <option value="">{titlesText.select}</option>
                                    {visibleCategories.map((category) => (
                                        <option key={category.id} value={category.id}>
                                            {category.name}
                                        </option>
                                    ))}
                                </select>
                            </Field>
                            <Field label={titlesText.defaultAccount}>
                                <select
                                    id="conta-padrao"
                                    className={inputClass}
                                    value={form.data.default_account_id}
                                    onChange={(e) => form.setData('default_account_id', e.target.value)}
                                >
                                    <option value="">{titlesText.noDefaultAccount}</option>
                                    {accounts
                                        .filter((account) => account.active)
                                        .map((account) => (
                                            <option key={account.id} value={account.id}>
                                                {account.name}
                                            </option>
                                        ))}
                                </select>
                            </Field>
                            <Field label={titlesText.totalAmount} error={form.errors.amount_brl}>
                                <input
                                    id="valor"
                                    className={inputClass}
                                    inputMode="decimal"
                                    value={form.data.amount_brl}
                                    onChange={(e) => form.setData('amount_brl', e.target.value)}
                                    required
                                />
                            </Field>
                            <Field label={titlesText.installments}>
                                <input
                                    id="parcelas"
                                    className={inputClass}
                                    type="number"
                                    min="1"
                                    max="60"
                                    value={form.data.installments}
                                    onChange={(e) => form.setData('installments', e.target.value)}
                                    required
                                />
                            </Field>
                            <Field label={titlesText.description} error={form.errors.description}>
                                <input
                                    id="descricao"
                                    className={inputClass}
                                    maxLength={140}
                                    value={form.data.description}
                                    onChange={(e) => form.setData('description', e.target.value)}
                                    required
                                />
                            </Field>
                            <Field label={titlesText.documentNumber}>
                                <input
                                    id="documento"
                                    className={inputClass}
                                    maxLength={40}
                                    value={form.data.document_number}
                                    onChange={(e) => form.setData('document_number', e.target.value)}
                                />
                            </Field>
                            <Field label={titlesText.issueDate}>
                                <input
                                    id="emissao"
                                    className={inputClass}
                                    type="date"
                                    value={form.data.issued_on}
                                    onChange={(e) => form.setData('issued_on', e.target.value)}
                                    required
                                />
                            </Field>
                            <Field label={titlesText.firstDueDate}>
                                <input
                                    id="vencimento"
                                    className={inputClass}
                                    type="date"
                                    value={form.data.due_on}
                                    onChange={(e) => form.setData('due_on', e.target.value)}
                                    required
                                />
                            </Field>
                            <Field label={titlesText.competence}>
                                <input
                                    id="competencia"
                                    className={inputClass}
                                    type="month"
                                    value={form.data.competence_month.slice(0, 7)}
                                    onChange={(e) => form.setData('competence_month', `${e.target.value}-01`)}
                                    required
                                />
                            </Field>
                            <Field label={titlesText.contactId}>
                                <input
                                    id="contato"
                                    className={inputClass}
                                    type="number"
                                    min="1"
                                    value={form.data.contact_id}
                                    onChange={(e) => form.setData('contact_id', e.target.value)}
                                />
                            </Field>
                            <Field label={titlesText.caseId}>
                                <input
                                    id="processo"
                                    className={inputClass}
                                    type="number"
                                    min="1"
                                    value={form.data.legal_case_id}
                                    onChange={(e) => form.setData('legal_case_id', e.target.value)}
                                />
                            </Field>
                            {form.errors.category_id && (
                                <p role="alert" className="text-sm text-red-700">
                                    {form.errors.category_id}
                                </p>
                            )}
                            <button className={buttonClass} disabled={form.processing}>
                                {kind === 'pagar' ? titlesText.createPayable : titlesText.createReceivable}
                            </button>
                        </form>
                        <p className="mt-3 text-xs text-slate-600">{titlesText.installmentHelp}</p>
                    </section>
                )}
                <section aria-labelledby="titles-heading" className="space-y-3">
                    <h2 id="titles-heading" className="text-lg font-semibold">
                        {titlesText.titles}
                    </h2>
                    <div
                        className="overflow-x-auto rounded-lg border border-slate-200"
                        role="region"
                        aria-label={titlesText.titlesTable}
                        tabIndex={0}
                    >
                        <table className="min-w-[940px] w-full text-left text-sm">
                            <caption className="sr-only">{titlesText.titlesCaption}</caption>
                            <thead className="bg-slate-100">
                                <tr>
                                    <th scope="col" className="p-3">
                                        {titlesText.title}
                                    </th>
                                    <th scope="col" className="p-3">
                                        {titlesText.dueDate}
                                    </th>
                                    <th scope="col" className="p-3">
                                        {titlesText.categoryContact}
                                    </th>
                                    <th scope="col" className="p-3">
                                        {titlesText.amountBalance}
                                    </th>
                                    <th scope="col" className="p-3">
                                        {titlesText.status}
                                    </th>
                                    <th scope="col" className="p-3">
                                        {titlesText.settlementsActions}
                                    </th>
                                </tr>
                            </thead>
                            <tbody>
                                {titles.length === 0 ? (
                                    <tr>
                                        <td className="p-4" colSpan={6}>
                                            {titlesText.noTitles}
                                        </td>
                                    </tr>
                                ) : (
                                    titles.map((title) => (
                                        <tr key={title.id} className="border-t align-top">
                                            <th scope="row" className="p-3 font-medium">
                                                <p>{title.description}</p>
                                                {title.document_number && (
                                                    <p className="text-xs text-slate-600">
                                                        {titlesText.document}: {title.document_number}
                                                    </p>
                                                )}
                                                {title.installment_index && (
                                                    <p className="text-xs text-slate-600">
                                                        {titlesText.installment} {title.installment_index}/
                                                        {title.installment_total}
                                                    </p>
                                                )}
                                                {title.case_reference && (
                                                    <p className="text-xs text-slate-600">{title.case_reference}</p>
                                                )}
                                            </th>
                                            <td className="p-3">
                                                {datePtBr(title.due_on)}
                                                {title.overdue && (
                                                    <p className="font-medium text-red-700">
                                                        {titlesText.overdueStatus}
                                                    </p>
                                                )}
                                            </td>
                                            <td className="p-3">
                                                {title.category_name}
                                                <p className="text-xs text-slate-600">{title.contact_name ?? ''}</p>
                                            </td>
                                            <td className="p-3">
                                                {money(title.amount_cents)}
                                                <p className="text-xs text-slate-600">
                                                    {titlesText.balance}: {money(title.outstanding_cents)}
                                                </p>
                                            </td>
                                            <td className="p-3">
                                                {titlesText.statusValues[
                                                    title.status as keyof typeof titlesText.statusValues
                                                ] ?? title.status}
                                            </td>
                                            <td className="p-3">
                                                <SettlementActions
                                                    title={title}
                                                    accounts={accounts}
                                                    settlements={settlements}
                                                    chargeConfig={charge_settings.find(
                                                        (item) => item.title_id === title.id,
                                                    )}
                                                    reminders={reminders}
                                                    chargePreview={charge_previews.find(
                                                        (item) => item.title_id === title.id,
                                                    )}
                                                    previewDate={preview_date}
                                                    canManage={canManage}
                                                />
                                            </td>
                                        </tr>
                                    ))
                                )}
                            </tbody>
                        </table>
                    </div>
                </section>
            </div>
        </ErpLayout>
    );
}
