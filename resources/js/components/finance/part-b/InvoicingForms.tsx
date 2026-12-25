import { type InertiaFormProps, useForm } from '@inertiajs/react';
import { type FormEvent, Fragment } from 'react';

import { invoicingText as text } from '../../../i18n/invoicing';
import { Button, Card, CardDescription, CardTitle, FormField, Input, Notice, Select } from '../../ui';
import {
    brDate,
    type Invoice,
    type InvoicingCategory,
    type IssSettings,
    money,
    type NfseDocumentSummary,
    type WithholdingPreview,
} from './invoicing-types';
import { ShowInPortalField } from '../InvoicePortalChoice';
import { CancelInvoiceSection, NsfeRecordSection } from './InvoiceRecordDialogs';
import { isConflict, isLateConflictClosed, isNoteSeen } from './nfse-notes';
import { useSimplesHint } from './useSimplesHint';

const checkbox = 'ax-focus-ring size-5 accent-primary';

function WithheldAmounts({ preview }: { preview: WithholdingPreview }) {
    const labels = text.withholdingPreview;
    const amount = (cents: string | null) => (cents === null ? labels.notCalculated : money(cents));
    const typed = preview.typed_withheld_cents ?? null;
    const calculated: [string, string | null][] = [
        [labels.irrf, preview.irrf_cents],
        [labels.csll, preview.csll_cents],
    ];
    // A typed amount takes the place of what is not calculated.
    const federal: typeof calculated =
        typed === null
            ? calculated
            : [...calculated.filter(([, cents]) => cents !== null), [text.typedWithholding.row, typed]];
    const rows: typeof calculated = [...federal, [labels.iss, preview.iss_cents]];
    return (
        <>
            {rows.map(([label, cents]) => (
                <Fragment key={label}>
                    <dt>{label}</dt>
                    <dd className="text-right">{amount(cents)}</dd>
                </Fragment>
            ))}
            <dt className="font-semibold">{labels.net}</dt>
            <dd className="text-right font-semibold">{amount(preview.net_cents)}</dd>
        </>
    );
}

/** Who made the federal amounts: a person, or nobody yet. */
function FederalNote({ preview }: { preview: WithholdingPreview }) {
    const { previewNote, previewReplaces } = text.typedWithholding;
    if (preview.typed_withheld_cents != null) {
        if (preview.missing_answer !== null) return null;
        const replaces = preview.typed_field === 'orgao_publico' ? ` ${previewReplaces}` : '';
        return <p className="mt-2 text-warning-emphasis">{`${previewNote}${replaces}`}</p>;
    }
    if (preview.contributions_from === null) return null;
    return (
        <p className="mt-2 text-warning-emphasis">
            {text.withholdingPreview.contributionsFrom(brDate(preview.contributions_from))}
        </p>
    );
}

export function WithholdingPreviewBox({ preview }: { preview: WithholdingPreview }) {
    const labels = text.withholdingPreview;
    const notes = preview.withholding_notes ?? [];
    return (
        <section
            aria-label={labels.title}
            className="rounded-control border border-border bg-surface-subtle p-3 text-sm"
        >
            <h4 className="font-semibold text-foreground">{labels.title}</h4>
            <dl className="mt-2 grid grid-cols-2 gap-x-3 gap-y-1 tabular-nums">
                <dt>{labels.gross}</dt>
                <dd className="text-right">{money(preview.gross_cents)}</dd>
                {preview.missing_answer === null && <WithheldAmounts preview={preview} />}
            </dl>
            {preview.missing_answer !== null && <p className="mt-2 text-warning-emphasis">{preview.missing_answer}</p>}
            {notes.map((note) => (
                <p key={note} className="mt-2">
                    {note}
                </p>
            ))}
            {preview.public_body_payer && notes.length === 0 && (
                <p className="mt-2 text-warning-emphasis">{text.publicPayerClientNotice}</p>
            )}
            <FederalNote preview={preview} />
            <p className="mt-2 text-xs text-foreground-muted">{labels.note}</p>
        </section>
    );
}

/** Inline selector on a draft invoice so staff can answer whether a company client is Simples Nacional. */
export function ClientSimplesForm({ clientId, value }: { clientId: number; value: boolean | null }) {
    const hint = useSimplesHint();
    const form = useForm({ is_simples_nacional: value === null ? '' : String(value) });
    function submit(event: FormEvent) {
        event.preventDefault();
        if (form.data.is_simples_nacional === '') return;
        form.transform((data) => ({ is_simples_nacional: data.is_simples_nacional === 'true' }));
        form.patch(`/erp/financeiro/faturamento/clientes/${clientId}/simples`, {
            preserveScroll: true,
            preserveState: 'errors',
        });
    }
    return (
        <form className="grid gap-2 rounded-control border border-border bg-surface-subtle p-3" onSubmit={submit}>
            <FormField label={text.clientSimplesLabel} hint={hint} error={form.errors.is_simples_nacional}>
                <Select
                    value={form.data.is_simples_nacional}
                    onChange={(event) => form.setData('is_simples_nacional', event.target.value)}
                >
                    <option value="">{text.clientSimplesUnset}</option>
                    <option value="false">{text.clientSimplesNo}</option>
                    <option value="true">{text.clientSimplesYes}</option>
                </Select>
            </FormField>
            <Button
                type="submit"
                size="sm"
                variant="secondary"
                className="justify-self-start"
                disabled={form.processing || form.data.is_simples_nacional === ''}
            >
                {text.saveClientSimples}
            </Button>
        </form>
    );
}

const percent = (bps: number) => (bps / 100).toFixed(2);
type IssForm = InertiaFormProps<{ iss_rate_percent: string; iss_withheld: boolean; iss_fixo: boolean }>;

function IssCheck({
    form,
    name,
    label,
    disabled = false,
}: {
    form: IssForm;
    name: 'iss_withheld' | 'iss_fixo';
    label: string;
    disabled?: boolean;
}) {
    return (
        <label className="flex min-h-11 items-center gap-3 text-sm text-foreground">
            <input
                className={checkbox}
                type="checkbox"
                disabled={disabled}
                checked={form.data[name]}
                onChange={(event) => form.setData(name, event.target.checked)}
            />
            {label}
        </label>
    );
}

function IssRateField({ form, isAdmin }: { form: IssForm; isAdmin: boolean }) {
    return (
        <FormField
            label={text.issRate}
            hint={isAdmin ? text.issRateHint : text.issRateAdminOnly}
            error={form.errors.iss_rate_percent}
        >
            <Input
                className="h-12 text-base"
                type="number"
                inputMode="decimal"
                min="0.01"
                max="5"
                step="0.01"
                disabled={!isAdmin}
                value={form.data.iss_rate_percent}
                onChange={(event) => form.setData('iss_rate_percent', event.target.value)}
            />
        </FormField>
    );
}

/** Rates typed before there was one place for them. A person chooses, ActaZ does not. */
function OldRates({ options }: { options: number[] }) {
    const [only] = options;
    if (only === undefined) return null;
    const rates = options.map((bps) => percent(bps).replace('.', ','));
    const message =
        options.length === 1 && only > 500
            ? text.issRateTooHigh(rates[0])
            : text.issRatesFound(rates.map((rate) => `${rate}%`).join(', '));
    return <Notice tone="warning" title={message} />;
}

type IssSettingsProps = { settings: IssSettings; rateOptions: number[]; isAdmin: boolean };

export function IssSettingsForm({ settings, rateOptions, isAdmin }: IssSettingsProps) {
    const form = useForm({
        iss_rate_percent: settings.iss_rate_bps === null ? '' : percent(settings.iss_rate_bps),
        iss_withheld: settings.iss_withheld,
        iss_fixo: settings.iss_fixo,
    });
    function submit(event: FormEvent) {
        event.preventDefault();
        form.patch('/erp/financeiro/faturamento/configuracoes', { preserveScroll: true, preserveState: 'errors' });
    }
    return (
        <Card as="section" className="grid gap-3 p-4 sm:p-6" aria-labelledby="iss-settings-title">
            <div>
                <CardTitle as="h2" id="iss-settings-title">
                    {text.issSettings}
                </CardTitle>
                <CardDescription>{text.issSettingsDescription}</CardDescription>
            </div>
            <OldRates options={rateOptions} />
            <form className="grid max-w-xl gap-3" onSubmit={submit}>
                <IssRateField form={form} isAdmin={isAdmin} />
                <div>
                    <IssCheck form={form} name="iss_withheld" label={text.issWithheldByCompanies} disabled={!isAdmin} />
                    <IssCheck form={form} name="iss_fixo" label={text.issFixed} />
                </div>
                <p className="text-sm text-foreground-muted">{text.issFixedNote}</p>
                <Button type="submit" variant="secondary" className="justify-self-start" disabled={form.processing}>
                    {text.saveIssSettings}
                </Button>
            </form>
        </Card>
    );
}

/** What a person must answer before the invoice can be issued. */
function MissingAnswer({ errors }: { errors: Record<string, string | undefined> }) {
    const missing = errors.iss_settings;
    return missing ? <Notice tone="danger" role="alert" title={missing} /> : null;
}

type EmitProps = {
    invoiceId: number;
    categories: InvoicingCategory[];
    defaultCategory: number | undefined;
    legalForm: string;
    today: string;
    /** Asked before the invoice is issued; `false` stops it. */
    isReady?: () => boolean;
};

const revenueCategories = (categories: InvoicingCategory[]) =>
    categories.filter(
        (category) => category.active && category.nature === 'receita' && category.code !== 'reembolso_despesas',
    );

function CategoryField({
    categories,
    value,
    onChange,
}: {
    categories: InvoicingCategory[];
    value: string;
    onChange: (value: string) => void;
}) {
    return (
        <FormField label={text.revenueCategory}>
            <Select required value={value} onChange={(event) => onChange(event.target.value)}>
                <option value="">{text.select}</option>
                {revenueCategories(categories).map((category) => (
                    <option key={category.id} value={category.id}>
                        {category.name}
                        {category.code === 'honorarios_contratuais' ? text.categoryDefault : ''}
                    </option>
                ))}
            </Select>
        </FormField>
    );
}

type DateFieldProps = { label: string; error?: string; value: string; onChange: (value: string) => void };

function DateField({ label, error, value, onChange }: DateFieldProps) {
    return (
        <FormField label={label} error={error}>
            <Input required type="date" value={value} onChange={(event) => onChange(event.target.value)} />
        </FormField>
    );
}

export function EmitForm({ invoiceId, categories, defaultCategory, legalForm, today, isReady }: EmitProps) {
    const form = useForm({
        category_id: defaultCategory ? String(defaultCategory) : '',
        issued_on: today,
        due_on: '',
        show_in_portal: false,
    });
    function submit(event: FormEvent) {
        event.preventDefault();
        if (isReady?.() === false) return;
        const url = `/erp/financeiro/faturamento/${invoiceId}/emissao`;
        form.post(url, { preserveScroll: true, preserveState: 'errors' });
    }
    const day = (name: 'issued_on' | 'due_on') => ({
        error: form.errors[name],
        value: form.data[name],
        onChange: (value: string) => form.setData(name, value),
    });
    const showInPortal = (value: boolean) => form.setData('show_in_portal', value);
    return (
        <form className="grid gap-2" onSubmit={submit}>
            <CategoryField
                categories={categories}
                value={form.data.category_id}
                onChange={(value) => form.setData('category_id', value)}
            />
            <DateField label={text.issueDate} {...day('issued_on')} />
            <DateField label={text.dueDate} {...day('due_on')} />
            <ShowInPortalField
                value={form.data.show_in_portal}
                error={form.errors.show_in_portal}
                onChange={showInPortal}
            />
            <MissingAnswer errors={form.errors} />
            <Button type="submit" disabled={form.processing}>
                {legalForm === 'autonomo_pf' ? text.emitReceipt : text.emitInvoice}
            </Button>
        </form>
    );
}

export function isActiveProductionNfse(doc: NfseDocumentSummary | undefined): boolean {
    return Boolean(
        doc &&
        doc.environment === 'producao' &&
        ['preparada', 'enviando', 'autorizada', 'incerta', 'nao_localizada', 'cancelando'].includes(doc.status),
    );
}

/** What to say before the invoice is cancelled. The server decides; this explains it in advance. */
function cancellationWarning(invoice: Invoice, doc: NfseDocumentSummary | undefined): string | null {
    if (isConflict(doc) && isActiveProductionNfse(doc)) return text.nfse.conflictBlocksCancelNote;
    if (isNoteSeen(doc) && isActiveProductionNfse(doc)) return text.nfse.noteSeenBlocksCancelNote;
    if (isActiveProductionNfse(doc)) return text.nfse.invoiceCancelBlockedNote;
    if (doc?.environment !== 'producao') return null;
    const recorded = Boolean(invoice.nsfe_number || invoice.nsfe_issued_on || invoice.has_nsfe_xml);
    if (doc.replaced && !recorded) return text.nfse.replacedBlocksCancelNote;
    if (isLateConflictClosed(doc)) return text.nfse.closedLateCancelNote;
    return doc.status === 'encerrada_sem_nota' ? text.nfse.closedCancelNote : null;
}

type RecordProps = {
    invoice: Invoice;
    nfseDoc: NfseDocumentSummary | undefined;
    isAdmin: boolean;
    onClosed: () => void;
};

/** An active electronic note excludes the manual record, except a note that only an administrator can register. */
export function ManualNsfeRecord({ invoice, nfseDoc, isAdmin, onClosed }: RecordProps) {
    const active = isActiveProductionNfse(nfseDoc);
    const seen = active && isNoteSeen(nfseDoc);
    return (
        <NsfeRecordSection
            invoice={invoice}
            seenNumber={seen ? nfseDoc?.nfse_number : null}
            hasActiveAutomated={active && !(seen && isAdmin)}
            onClosed={onClosed}
        />
    );
}

/** What only a finance manager does with an issued invoice: record the NFS-e by hand and cancel. */
export function IssuedActions({ autonomous, ...props }: RecordProps & { autonomous: boolean }) {
    const { invoice, nfseDoc, onClosed } = props;
    return (
        <>
            {autonomous ? (
                <p className="text-sm text-foreground-muted">{text.receiptDocument}</p>
            ) : (
                <ManualNsfeRecord {...props} />
            )}
            <CancelInvoiceSection
                invoice={invoice}
                warning={cancellationWarning(invoice, nfseDoc)}
                onClosed={onClosed}
            />
        </>
    );
}
