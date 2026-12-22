import { Link, router } from '@inertiajs/react';

import { invoicingText as text } from '../../../i18n/invoicing';
import { useSingleFlight } from '../../../lib/useSingleFlight';
import {
    Badge,
    type BadgeTone,
    Button,
    buttonClasses,
    Card,
    CardDescription,
    CardTitle,
    FormField,
    Input,
    Select,
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeaderCell,
    TableRow,
} from '../../ui';
import { DraftEditor } from './DraftEditor';
import { EmitForm, IssuedActions, WithholdingPreviewBox } from './InvoicingForms';
import {
    type DraftItem,
    type ExpenseQueueItem,
    type Invoice,
    type InvoicingCategory,
    type InvoicingFilters,
    money,
    type QueueItem,
    shortMonth,
    statusLabel,
    type WithholdingPreview,
} from './invoicing-types';

export type InvoiceListProps = {
    invoices: Invoice[];
    drafts: Record<number, DraftItem[]>;
    withholdingPreviews?: Record<number, WithholdingPreview>;
    queue: QueueItem[];
    expenseQueue: ExpenseQueueItem[];
    categories: InvoicingCategory[];
    defaultCategory: number | undefined;
    canManage: boolean;
    canAddManual: boolean;
    legalForm: string;
    today: string;
    filters: InvoicingFilters;
};

const statusTone: Record<string, BadgeTone> = { rascunho: 'neutral', emitida: 'success', cancelada: 'danger' };

function InvoiceFilters({ filters }: { filters: InvoicingFilters }) {
    const csv = `/erp/financeiro/faturamento.csv?status=${encodeURIComponent(filters.status ?? '')}&client_id=${encodeURIComponent(String(filters.client_id ?? ''))}&month=${encodeURIComponent(filters.month ?? '')}`;
    return (
        <form method="get" action="/erp/financeiro/faturamento" className="grid gap-3 sm:grid-cols-4">
            <FormField label={text.statusFilter}>
                <Select name="status" defaultValue={filters.status ?? ''}>
                    <option value="">{text.allStatuses}</option>
                    <option value="rascunho">{text.draftStatus}</option>
                    <option value="emitida">{text.issuedStatus}</option>
                    <option value="cancelada">{text.canceledStatus}</option>
                </Select>
            </FormField>
            <FormField label={text.clientFilter}>
                <Input type="number" min="1" name="client_id" defaultValue={filters.client_id ?? ''} />
            </FormField>
            <FormField label={text.competenceFilter}>
                <Input type="month" name="month" defaultValue={filters.month ?? ''} />
            </FormField>
            <Button type="submit" variant="secondary" className="self-end">
                {text.filter}
            </Button>
            <a className={buttonClasses('secondary', 'md', 'self-end')} href={csv}>
                {text.exportCsv}
            </a>
        </form>
    );
}

function RemoveDraft({ invoiceId }: { invoiceId: number }) {
    const { run, sending } = useSingleFlight();
    const remove = () =>
        void run((done) =>
            router.delete(`/erp/financeiro/faturamento/${invoiceId}`, {
                preserveScroll: true,
                onFinish: done,
            }),
        );
    return (
        <Button variant="secondary" disabled={sending} onClick={remove}>
            {text.removeDraft}
        </Button>
    );
}

function DraftActions({ invoice, props }: { invoice: Invoice; props: InvoiceListProps }) {
    const preview = props.withholdingPreviews?.[invoice.id];
    const forClient = <T extends { client_id: number }>(rows: T[]) =>
        rows.filter((row) => row.client_id === invoice.client_contact_id);
    return (
        <>
            <DraftEditor
                invoice={invoice}
                items={props.drafts[invoice.id] ?? []}
                queue={forClient(props.queue)}
                expenseQueue={forClient(props.expenseQueue)}
                canAddManual={props.canAddManual}
            />
            {preview ? <WithholdingPreviewBox preview={preview} /> : null}
            <EmitForm
                invoiceId={invoice.id}
                categories={props.categories}
                defaultCategory={props.defaultCategory}
                legalForm={props.legalForm}
                today={props.today}
            />
            <RemoveDraft invoiceId={invoice.id} />
        </>
    );
}

function InvoiceActions({ invoice, props }: { invoice: Invoice; props: InvoiceListProps }) {
    const autonomous = props.legalForm === 'autonomo_pf';
    return (
        <div className="grid gap-3">
            {invoice.status === 'rascunho' && props.canManage ? (
                <DraftActions invoice={invoice} props={props} />
            ) : (
                <Link className={buttonClasses('secondary')} href={`/erp/financeiro/faturamento/${invoice.id}/cliente`}>
                    {autonomous ? text.viewReceipt : text.viewClientInvoice}
                </Link>
            )}
            {invoice.has_free_text && (
                <p role="status" className="text-warning-emphasis">
                    {text.freeTextWarning}
                </p>
            )}
            {invoice.status === 'emitida' && !autonomous && !invoice.nsfe_number && (
                <p role="status" className="text-warning-emphasis">
                    {text.nsfeWarning}
                </p>
            )}
            {invoice.status === 'emitida' && props.canManage && (
                <IssuedActions invoice={invoice} autonomous={autonomous} />
            )}
        </div>
    );
}

function InvoiceRow({ invoice, props }: { invoice: Invoice; props: InvoiceListProps }) {
    return (
        <TableRow>
            <TableCell className="whitespace-nowrap">
                {invoice.invoice_number ?? text.draftNumber(invoice.id)}
            </TableCell>
            <TableCell className="whitespace-nowrap">{invoice.client_name}</TableCell>
            <TableCell className="tabular-nums">{shortMonth(invoice.competence_month)}</TableCell>
            <TableCell>
                <Badge tone={statusTone[invoice.status] ?? 'neutral'}>{statusLabel(invoice.status)}</Badge>
            </TableCell>
            <TableCell className="whitespace-nowrap tabular-nums">{money(invoice.gross_cents)}</TableCell>
            <TableCell className="whitespace-nowrap tabular-nums">{money(invoice.expense_cents)}</TableCell>
            <TableCell className="whitespace-nowrap tabular-nums">{money(invoice.net_cents)}</TableCell>
            <TableCell className="min-w-72">
                <InvoiceActions invoice={invoice} props={props} />
            </TableCell>
        </TableRow>
    );
}

export function InvoiceListSection(props: InvoiceListProps) {
    const headers = [
        text.number,
        text.client,
        text.competence,
        text.status,
        text.feeGross,
        text.reimbursementSubtotal,
        text.net,
        text.actions,
    ];
    return (
        <Card as="section" className="grid gap-4 p-4 sm:p-6" aria-labelledby="invoice-list-title">
            <div>
                <CardTitle as="h2" id="invoice-list-title">
                    {text.invoices}
                </CardTitle>
                <CardDescription>{text.nsfeNonBlocking}</CardDescription>
            </div>
            <InvoiceFilters filters={props.filters} />
            <Table caption={text.invoiceListRegion} captionHidden>
                <TableHead>
                    <tr>
                        {headers.map((label) => (
                            <TableHeaderCell key={label}>{label}</TableHeaderCell>
                        ))}
                    </tr>
                </TableHead>
                <TableBody>
                    {props.invoices.map((invoice) => (
                        <InvoiceRow key={invoice.id} invoice={invoice} props={props} />
                    ))}
                </TableBody>
            </Table>
        </Card>
    );
}
