import { type InertiaFormProps, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { invoicingText as text } from '../../../i18n/invoicing';
import { Button, buttonClasses, Card, CardDescription, CardTitle, FormField, Input, Select } from '../../ui';
import {
    type Invoice,
    type InvoicingCategory,
    money,
    type NfseDocumentSummary,
    type WithholdingPreview,
} from './invoicing-types';
import { NfseInvoicePanel } from './NfseInvoicePanel';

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

function useNsfeForm(invoice: Invoice) {
    const nsfe = useForm({
        nsfe_number: invoice.nsfe_number ?? '',
        nsfe_issued_on: invoice.nsfe_issued_on ?? '',
        nsfe_xml: null as File | null,
    });
    function submit(event: FormEvent) {
        event.preventDefault();
        nsfe.transform((data) => ({
            nsfe_number: data.nsfe_number || null,
            nsfe_issued_on: data.nsfe_issued_on || null,
            nsfe_xml: data.nsfe_xml,
        }));
        nsfe.patch(`/erp/financeiro/faturamento/${invoice.id}/nsfe`, { preserveScroll: true, preserveState: 'errors' });
    }
    return { nsfe, submit };
}

function NsfeForm({ invoice }: { invoice: Invoice }) {
    const { nsfe, submit } = useNsfeForm(invoice);
    return (
        <form className="grid gap-2" encType="multipart/form-data" onSubmit={submit}>
            <FormField label={text.nsfeNumber}>
                <Input
                    value={nsfe.data.nsfe_number}
                    onChange={(event) => nsfe.setData('nsfe_number', event.target.value)}
                />
            </FormField>
            <FormField label={text.nsfeDate}>
                <Input
                    type="date"
                    value={nsfe.data.nsfe_issued_on}
                    onChange={(event) => nsfe.setData('nsfe_issued_on', event.target.value)}
                />
            </FormField>
            <FormField label={text.nsfeXml}>
                <Input
                    className="py-1.5"
                    type="file"
                    accept=".xml,application/xml,text/xml"
                    onChange={(event) => nsfe.setData('nsfe_xml', event.target.files?.[0] ?? null)}
                />
            </FormField>
            <Button type="submit" variant="secondary" disabled={nsfe.processing}>
                {text.recordNsfe}
            </Button>
        </form>
    );
}

function CancelForm({ invoiceId }: { invoiceId: number }) {
    const cancel = useForm({ reason: '' });
    function submit(event: FormEvent) {
        event.preventDefault();
        cancel.post(`/erp/financeiro/faturamento/${invoiceId}/cancelamentos`, {
            preserveScroll: true,
            preserveState: 'errors',
        });
    }
    return (
        <form className="grid gap-2" onSubmit={submit}>
            <FormField label={text.cancellationReason}>
                <Input
                    maxLength={160}
                    value={cancel.data.reason}
                    onChange={(event) => cancel.setData('reason', event.target.value)}
                />
            </FormField>
            <Button type="submit" variant="danger" disabled={cancel.processing}>
                {text.cancelInvoice}
            </Button>
        </form>
    );
}

function NsfeBlock({ invoice, hasActiveAutomated }: { invoice: Invoice; hasActiveAutomated: boolean }) {
    const nsfeRecorded = Boolean(invoice.nsfe_number || invoice.nsfe_issued_on || invoice.has_nsfe_xml);
    return (
        <>
            {nsfeRecorded ? (
                <p role="status" className="text-sm text-foreground-muted">
                    {text.nsfeImmutable}
                </p>
            ) : !hasActiveAutomated ? (
                <NsfeForm invoice={invoice} />
            ) : null}
            {invoice.has_nsfe_xml && (
                <a className={buttonClasses('secondary')} href={`/erp/financeiro/faturamento/${invoice.id}/nsfe.xml`}>
                    {text.downloadNsfeXml}
                </a>
            )}
        </>
    );
}

export function isActiveProductionNfse(doc: NfseDocumentSummary | undefined): boolean {
    return Boolean(
        doc &&
        doc.environment === 'producao' &&
        ['preparada', 'enviando', 'autorizada', 'incerta', 'nao_localizada', 'cancelando'].includes(doc.status),
    );
}

type IssuedActionsProps = {
    invoice: Invoice;
    autonomous: boolean;
    nfseDoc: NfseDocumentSummary | undefined;
    nfseEnabled: boolean;
    nfseEnvironment: 'homologacao' | 'producao';
    canManage: boolean;
};

export function IssuedActions({
    invoice,
    autonomous,
    nfseDoc,
    nfseEnabled,
    nfseEnvironment,
    canManage,
}: IssuedActionsProps) {
    const hasActiveProductionNfse = isActiveProductionNfse(nfseDoc);
    return (
        <>
            {autonomous ? (
                <p className="text-sm text-foreground-muted">{text.receiptDocument}</p>
            ) : (
                <>
                    <NfseInvoicePanel
                        invoice={invoice}
                        doc={nfseDoc}
                        nfseEnabled={nfseEnabled}
                        nfseEnvironment={nfseEnvironment}
                        canManage={canManage}
                    />
                    <NsfeBlock invoice={invoice} hasActiveAutomated={hasActiveProductionNfse} />
                </>
            )}
            {hasActiveProductionNfse && (
                <p role="status" className="text-xs text-warning-emphasis">
                    {text.nfse.invoiceCancelBlockedNote}
                </p>
            )}
            <CancelForm invoiceId={invoice.id} />
        </>
    );
}
