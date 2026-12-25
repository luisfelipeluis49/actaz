import { Link, router } from '@inertiajs/react';
import { useRef, useState } from 'react';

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
    EmptyState,
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeaderCell,
    TableRow,
} from '../../ui';
import { DraftEditor } from './DraftEditor';
import { InvoiceFilterBar, isFiltered, pageAddress } from './InvoiceFilterBar';
import {
    ClientSimplesForm,
    EmitForm,
    IssuedActions,
    isActiveProductionNfse,
    ManualNsfeRecord,
    WithholdingPreviewBox,
} from './InvoicingForms';
import {
    brDate,
    type DraftItem,
    type ExpenseQueueItem,
    type Invoice,
    type InvoicePages,
    type InvoicingCategory,
    type InvoicingFilters,
    money,
    type NfseDocumentSummary,
    type QueueItem,
    shortMonth,
    stateOf,
    statusLabel,
    type WithholdingPreview,
} from './invoicing-types';
import { NfseInvoicePanel } from './NfseInvoicePanel';
import { Pager } from './Pager';
import { PayerForm } from './PayerForm';
import { TypedWithholdingForm } from './TypedWithholdingForm';
import { useFocusFallback } from './useFocusFallback';

export type InvoiceListProps = {
    invoices: Invoice[];
    pages: InvoicePages;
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
    nfseEnabled: boolean;
    nfseEnvironment: 'homologacao' | 'producao';
    nfseDocuments: Record<number, NfseDocumentSummary>;
    nfseTestDocuments: Record<number, NfseDocumentSummary>;
    isAdmin: boolean;
};

const statusTone: Record<string, BadgeTone> = {
    rascunho: 'neutral',
    emitida: 'info',
    aberta: 'info',
    parcial: 'warning',
    vencida: 'danger',
    paga: 'success',
    cancelada: 'neutral',
};

function RemoveDraft({ invoiceId }: { invoiceId: number }) {
    const { run, sending } = useSingleFlight();
    const remove = () =>
        void run((done) =>
            router.delete(`/erp/financeiro/faturamento/${invoiceId}`, {
                preserveScroll: true,
                preserveState: 'errors',
                onFinish: done,
            }),
        );
    return (
        // The last column is narrow, so these words need two lines.
        <Button
            variant="secondary"
            className="h-auto! min-h-11 py-2 text-left whitespace-normal!"
            disabled={sending}
            onClick={remove}
        >
            {text.removeDraft}
        </Button>
    );
}

type ActionsProps = { invoice: Invoice; props: InvoiceListProps };

type IssueProps = ActionsProps & { preview: WithholdingPreview | undefined };

/** An amount that is typed but not saved would be left out of the invoice, so it stops the issue at its field. */
function IssueDraft({ invoice, preview, props }: IssueProps) {
    const amount = useRef<HTMLInputElement>(null);
    const [unsaved, setUnsaved] = useState(false);
    const [tried, setTried] = useState(false);
    const isReady = () => {
        if (!unsaved) return true;
        setTried(true);
        amount.current?.focus();
        return false;
    };
    return (
        <>
            {preview?.typed_field && (
                <TypedWithholdingForm
                    invoiceId={invoice.id}
                    field={preview.typed_field}
                    cents={preview.typed_withheld_cents ?? null}
                    inputRef={amount}
                    onUnsaved={setUnsaved}
                    stopped={tried && unsaved ? text.typedWithholding.saveFirst : undefined}
                />
            )}
            <EmitForm
                invoiceId={invoice.id}
                categories={props.categories}
                defaultCategory={props.defaultCategory}
                legalForm={props.legalForm}
                today={props.today}
                isReady={isReady}
            />
        </>
    );
}

function DraftActions({ invoice, props }: ActionsProps) {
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
            {preview?.asks_payer && preview.payer && (
                <PayerForm
                    clientId={invoice.client_contact_id}
                    answers={preview.payer}
                    missing={preview.missing_answer !== null && preview.public_body_payer === true}
                />
            )}
            {invoice.client_is_company && !preview?.public_body_payer && (
                <ClientSimplesForm
                    clientId={invoice.client_contact_id}
                    value={invoice.client_is_simples_nacional ?? null}
                />
            )}
            <IssueDraft invoice={invoice} preview={preview} props={props} />
        </>
    );
}

/** Silent while an electronic note is under way: there is nothing to issue or register then. */
function NsfeWarning({ invoice, props }: { invoice: Invoice; props: InvoiceListProps }) {
    if (isActiveProductionNfse(props.nfseDocuments[invoice.id])) return null;
    return (
        <p role="status" className="text-warning-emphasis">
            {props.nfseEnabled ? text.nsfeWarningElectronic : text.nsfeWarning}
        </p>
    );
}

type ClosableProps = ActionsProps & { onClosed: () => void };

function NfsePanel({ invoice, props, onClosed }: ClosableProps) {
    return (
        <NfseInvoicePanel
            invoice={invoice}
            doc={props.nfseDocuments[invoice.id]}
            testDoc={props.nfseTestDocuments[invoice.id]}
            enabled={props.nfseEnabled}
            environment={props.nfseEnvironment}
            canManage={props.canManage}
            isAdmin={props.isAdmin}
            onClosed={onClosed}
        />
    );
}

/** Everybody with finance access sees the state of the note; acting on it needs management. */
function IssuedInvoice({ invoice, props, onClosed }: ClosableProps) {
    const autonomous = props.legalForm === 'autonomo_pf';
    const doc = props.nfseDocuments[invoice.id];
    return (
        <>
            {!autonomous && (props.canManage || doc) && (
                <NfsePanel invoice={invoice} props={props} onClosed={onClosed} />
            )}
            {props.canManage && (
                <IssuedActions
                    invoice={invoice}
                    autonomous={autonomous}
                    nfseDoc={doc}
                    isAdmin={props.isAdmin}
                    onClosed={onClosed}
                />
            )}
        </>
    );
}

/** A note can come back after its invoice was cancelled. It may be valid, so it still has to be settled. */
function NoteOfCancelledInvoice({ invoice, props, onClosed }: ClosableProps) {
    const doc = props.nfseDocuments[invoice.id];
    if (!isActiveProductionNfse(doc)) return null;
    return (
        <>
            <p role="status" className="text-warning-emphasis">
                {text.nfse.noteOfCancelledInvoice}
            </p>
            <NfsePanel invoice={invoice} props={props} onClosed={onClosed} />
            {props.canManage && (
                <ManualNsfeRecord invoice={invoice} nfseDoc={doc} isAdmin={props.isAdmin} onClosed={onClosed} />
            )}
        </>
    );
}

function InvoiceActions({ invoice, props }: ActionsProps) {
    const autonomous = props.legalForm === 'autonomo_pf';
    const { ref, focusCell } = useFocusFallback();
    return (
        <div ref={ref} tabIndex={-1} className="ax-focus-ring grid gap-3 rounded-control">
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
                <NsfeWarning invoice={invoice} props={props} />
            )}
            {invoice.status === 'emitida' && <IssuedInvoice invoice={invoice} props={props} onClosed={focusCell} />}
            {invoice.status === 'cancelada' && (
                <NoteOfCancelledInvoice invoice={invoice} props={props} onClosed={focusCell} />
            )}
        </div>
    );
}

/** A draft still shows its amount before withholding, so its typed amount is in the preview. */
function FederalNote({ invoice }: { invoice: Invoice }) {
    const typed = invoice.typed_withheld_cents ?? null;
    if (invoice.status === 'rascunho' || (typed === null && invoice.csll_cents !== null)) return null;
    return (
        <p className="mt-0.5 whitespace-normal text-xs text-warning-emphasis">
            {typed === null ? text.contributionsNotCalculatedShort : text.typedWithholding.shortAmount(money(typed))}
        </p>
    );
}

/** The state of the invoice, when it is due and what is missing of a payment that began or is late. */
function StatusCell({ invoice }: { invoice: Invoice }) {
    const state = stateOf(invoice);
    const { due_on: due, outstanding_cents: outstanding } = invoice;
    const isMissing = (state === 'parcial' || state === 'vencida') && outstanding !== undefined;
    return (
        <TableCell>
            <Badge tone={statusTone[state] ?? 'neutral'}>{statusLabel(state)}</Badge>
            {due && state !== 'paga' && state !== 'cancelada' && (
                <p className="mt-1 whitespace-nowrap text-xs text-foreground-muted">
                    {state === 'vencida' ? text.wasDueOn(brDate(due)) : text.dueOn(brDate(due))}
                </p>
            )}
            {isMissing && (
                <p className="mt-0.5 whitespace-nowrap text-xs text-foreground-muted">
                    {text.stillToReceive(money(outstanding))}
                </p>
            )}
        </TableCell>
    );
}

const COLUMNS = 8;

/** The forms of a draft need the whole width: under its row, and still in sight when the table scrolls sideways. */
function DraftRow({ invoice, props }: ActionsProps) {
    return (
        <TableRow>
            <TableCell colSpan={COLUMNS} className="whitespace-normal">
                <div className="sticky left-4 max-w-[calc(100cqw-2.125rem)]">
                    <InvoiceActions invoice={invoice} props={props} />
                </div>
            </TableCell>
        </TableRow>
    );
}

function InvoiceRows({ invoice, props }: ActionsProps) {
    const isOpenDraft = invoice.status === 'rascunho' && props.canManage;
    return (
        <>
            <SummaryRow invoice={invoice} props={props} isOpenDraft={isOpenDraft} />
            {isOpenDraft && <DraftRow invoice={invoice} props={props} />}
        </>
    );
}

function SummaryRow({ invoice, props, isOpenDraft }: ActionsProps & { isOpenDraft: boolean }) {
    return (
        <TableRow>
            <TableCell className="whitespace-nowrap">
                {invoice.invoice_number ?? text.draftNumber(invoice.id)}
            </TableCell>
            <TableCell className="whitespace-nowrap">{invoice.client_name}</TableCell>
            <TableCell className="tabular-nums">{shortMonth(invoice.competence_month)}</TableCell>
            <StatusCell invoice={invoice} />
            <TableCell className="whitespace-nowrap tabular-nums">{money(invoice.gross_cents)}</TableCell>
            <TableCell className="whitespace-nowrap tabular-nums">{money(invoice.expense_cents)}</TableCell>
            <TableCell className="whitespace-nowrap tabular-nums">
                <p>{money(invoice.net_cents)}</p>
                <FederalNote invoice={invoice} />
            </TableCell>
            <TableCell className={isOpenDraft ? undefined : 'min-w-72'}>
                {isOpenDraft ? (
                    <RemoveDraft invoiceId={invoice.id} />
                ) : (
                    <InvoiceActions invoice={invoice} props={props} />
                )}
            </TableCell>
        </TableRow>
    );
}

function InvoiceTable(props: InvoiceListProps) {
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
                    <InvoiceRows key={invoice.id} invoice={invoice} props={props} />
                ))}
            </TableBody>
        </Table>
    );
}

function InvoicePager({ pages, filters }: Pick<InvoiceListProps, 'pages' | 'filters'>) {
    const { page, per_page: size, total } = pages;
    return (
        <Pager
            label={text.invoicePages}
            page={page}
            lastPage={Math.ceil(total / size)}
            href={(to) => pageAddress(filters, to)}
            summary={text.pageSummary((page - 1) * size + 1, Math.min(page * size, total), total)}
        />
    );
}

export function InvoiceListSection(props: InvoiceListProps) {
    return (
        <Card as="section" className="grid gap-4 p-4 sm:p-6" aria-labelledby="invoice-list-title">
            <div>
                <CardTitle as="h2" id="invoice-list-title">
                    {text.invoices}
                </CardTitle>
                <CardDescription>
                    {props.nfseEnabled ? text.nsfeNonBlockingElectronic : text.nsfeNonBlocking}
                </CardDescription>
            </div>
            <InvoiceFilterBar filters={props.filters} />
            {props.invoices.length === 0 ? (
                <EmptyState
                    title={isFiltered(props.filters) ? 'Nenhuma fatura com estes filtros' : 'Nenhuma fatura ainda'}
                />
            ) : (
                <div className="@container">
                    <InvoiceTable {...props} />
                </div>
            )}
            <InvoicePager pages={props.pages} filters={props.filters} />
        </Card>
    );
}
