import { type InertiaFormProps, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { invoicingText as text } from '../../../i18n/invoicing';
import { Button, Card, CardDescription, CardTitle, FormField, Input, Select } from '../../ui';
import {
    type Invoice,
    type InvoicingCategory,
    money,
    type NfseDocumentSummary,
    type WithholdingPreview,
} from './invoicing-types';
import { CancelInvoiceSection, NsfeRecordSection } from './InvoiceRecordDialogs';
import { isConflict, isLateConflictClosed, isNoteSeen } from './nfse-notes';

const checkbox = 'ax-focus-ring size-5 accent-primary';

export function WithholdingPreviewBox({ preview }: { preview: WithholdingPreview }) {
    const labels = text.withholdingPreview;
    return (
        <section
            aria-label={labels.title}
            className="rounded-control border border-border bg-surface-subtle p-3 text-sm"
        >
            <h4 className="font-semibold text-foreground">{labels.title}</h4>
            <dl className="mt-2 grid grid-cols-2 gap-x-3 gap-y-1 tabular-nums">
                <dt>{labels.gross}</dt>
                <dd className="text-right">{money(preview.gross_cents)}</dd>
                <dt>{labels.irrf}</dt>
                <dd className="text-right">{money(preview.irrf_cents)}</dd>
                <dt>{labels.csrf}</dt>
                <dd className="text-right">{money(preview.csrf_cents)}</dd>
                <dt>{labels.iss}</dt>
                <dd className="text-right">{money(preview.iss_cents)}</dd>
                <dt className="font-semibold">{labels.net}</dt>
                <dd className="text-right font-semibold">{money(preview.net_cents)}</dd>
            </dl>
            <p className="mt-2 text-xs text-foreground-muted">{labels.note}</p>
        </section>
    );
}

type IssForm = InertiaFormProps<{ iss_retention_percent: string; iss_fixo: boolean }>;

function IssFields({ form }: { form: IssForm }) {
    return (
        <>
            <FormField label={text.issRetentionRate}>
                <Input
                    className="h-12 text-base"
                    type="number"
                    inputMode="decimal"
                    min="0"
                    max="100"
                    step="0.01"
                    value={form.data.iss_retention_percent}
                    onChange={(event) => form.setData('iss_retention_percent', event.target.value)}
                />
            </FormField>
            <label className="flex items-center gap-3 text-sm text-foreground sm:self-end sm:pb-3">
                <input
                    className={checkbox}
                    type="checkbox"
                    checked={form.data.iss_fixo}
                    onChange={(event) => form.setData('iss_fixo', event.target.checked)}
                />
                {text.issFixed}
            </label>
        </>
    );
}

export function IssSettingsForm({ retentionBps, issFixo }: { retentionBps: number; issFixo: boolean }) {
    const form = useForm({ iss_retention_percent: (retentionBps / 100).toFixed(2), iss_fixo: issFixo });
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
            <form className="grid max-w-xl gap-4 sm:grid-cols-[minmax(0,1fr)_auto]" onSubmit={submit}>
                <IssFields form={form} />
                <p className="text-sm text-foreground-muted sm:col-span-2">{text.issFixedNote}</p>
                <Button type="submit" variant="secondary" className="justify-self-start" disabled={form.processing}>
                    {text.saveIssSettings}
                </Button>
            </form>
        </Card>
    );
}

type EmitProps = {
    invoiceId: number;
    categories: InvoicingCategory[];
    defaultCategory: number | undefined;
    legalForm: string;
    today: string;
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

export function EmitForm({ invoiceId, categories, defaultCategory, legalForm, today }: EmitProps) {
    const form = useForm({ category_id: defaultCategory ? String(defaultCategory) : '', issued_on: today, due_on: '' });
    function submit(event: FormEvent) {
        event.preventDefault();
        form.post(`/erp/financeiro/faturamento/${invoiceId}/emissao`, {
            preserveScroll: true,
            preserveState: 'errors',
        });
    }
    return (
        <form className="grid gap-2" onSubmit={submit}>
            <CategoryField
                categories={categories}
                value={form.data.category_id}
                onChange={(value) => form.setData('category_id', value)}
            />
            <FormField label={text.issueDate}>
                <Input
                    required
                    type="date"
                    value={form.data.issued_on}
                    onChange={(event) => form.setData('issued_on', event.target.value)}
                />
            </FormField>
            <FormField label={text.dueDate}>
                <Input
                    required
                    type="date"
                    value={form.data.due_on}
                    onChange={(event) => form.setData('due_on', event.target.value)}
                />
            </FormField>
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
