import { Head } from '@inertiajs/react';

import { buttonClasses, cn } from '../../../components/ui';
import type { TypedKind } from '../../../components/finance/part-b/invoicing-types';
import { formatFinanceCents } from '../../../i18n/finance-money';
import { invoiceDocumentText } from '../../../i18n/invoice-document';
import { invoicingText as text } from '../../../i18n/invoicing';

type Invoice = {
    id: number;
    status: string;
    number: string | null;
    issued_on: string | null;
    due_on: string | null;
    competence_month: string;
    description: string;
    gross_cents: string;
    expense_cents: string;
    /** `null` when the typed amount replaces it. */
    irrf_cents: string | null;
    /** Federal taxes withheld by the client, typed by the firm; `null` when nobody typed them. */
    typed_withheld_cents?: string | null;
    /** What it stood for when the invoice was issued: the firm and the client can change later. */
    typed_withheld_kind?: TypedKind | null;
    /** `null` when it was not calculated. */
    csll_cents: string | null;
    csrf_cents: string;
    iss_cents: string;
    net_cents: string;
    nsfe_number: string | null;
    nsfe_issued_on: string | null;
    /** The rule of a public payer. Empty when the amounts were not calculated by one. */
    withholding_basis?: string | null;
    /** Nobody withholds IRRF or CSLL from the firm. */
    is_exempt?: boolean;
    irrf_rate_bps?: number;
    legacy_tax_rules?: boolean;
    autonomous: boolean;
    total_minutes: number;
};
type Item = {
    kind: string;
    description: string;
    minutes: number | null;
    worked_on: string | null;
    amount_cents: string | null;
    case_label: string | null;
    masked: boolean;
    band: string | null;
    rate_cents: string | null;
};

type Party = { name: string; document: string | null; contact: string[] };
type Parties = { firm: Party; client: Party };
/** Where the client pays. Each half is whole or `null`. */
type Payment = {
    bank_code: string | null;
    branch: string | null;
    account_number: string | null;
    pix_key: string | null;
    pix_key_kind: string | null;
};
type ClientPageProps = { invoice: Invoice; items: Item[]; parties: Parties; payment: Payment | null };

const money = (value: string) => formatFinanceCents(value);
const date = (value: string | null) => (value ? value.split('-').reverse().join('/') : '—');
const hours = (minutes: number) => `${Math.floor(minutes / 60)}:${String(minutes % 60).padStart(2, '0')}`;

const PRINT_CSS = `@media print{body{background:#fff!important}.invoice-print{max-width:none!important;margin:0!important;padding:0!important}.print-hide{display:none!important}*{-webkit-print-color-adjust:exact;print-color-adjust:exact}}.cancel-watermark{position:fixed;inset:0;display:grid;place-items:center;pointer-events:none;z-index:10;opacity:.14;font-size:clamp(4rem,18vw,12rem);font-weight:900;transform:rotate(-24deg)}`;
const th = 'border-b border-border-strong p-2 text-left font-semibold print:border-black';
const td = 'border-b border-border p-2 print:border-black/20';
const noticeClass =
    'my-3 rounded-control bg-warning-subtle p-3 text-warning-emphasis print:border print:border-black print:bg-white print:text-black';

function Letterhead({ firm }: { firm: Party }) {
    const lines = [firm.document, ...firm.contact].filter((line) => line !== null);
    return (
        <div className="mb-5">
            <p className="font-serif text-xl font-semibold break-words">{firm.name}</p>
            {lines.map((line) => (
                <p key={line} className="text-sm break-words">
                    {line}
                </p>
            ))}
        </div>
    );
}

type HeaderProps = { invoice: Invoice; documentLabel: string; parties: Parties };

function InvoiceHeader({ invoice, documentLabel, parties }: HeaderProps) {
    return (
        <header className="mb-6 border-b-2 border-foreground pb-5 print:border-black">
            <Letterhead firm={parties.firm} />
            <h1 className="my-2 font-serif text-3xl">
                {documentLabel} {invoice.number}
            </h1>
            {invoice.status === 'cancelada' && (
                <p role="status" className="font-extrabold text-danger print:text-black">
                    {text.invoiceCanceled}
                </p>
            )}
            <p className="my-3 break-words">
                {invoiceDocumentText.client}: <strong>{parties.client.name}</strong>
                {parties.client.document && <span className="block">{parties.client.document}</span>}
            </p>
            <p>{invoice.description}</p>
            <p className="tabular-nums">
                {text.issue}: {date(invoice.issued_on)} · {text.due}: {date(invoice.due_on)}
            </p>
        </header>
    );
}

/** Facts about the amounts that the client needs. Reminders for the firm stay on its own pages. */
function InvoiceNotices({ invoice }: { invoice: Invoice }) {
    const notDeducted = !invoice.typed_withheld_kind && invoice.csll_cents === null;
    const notices = [
        invoice.withholding_basis,
        notDeducted && invoiceDocumentText.contributionsNotDeducted,
        invoice.autonomous && invoiceDocumentText.receipt,
    ];
    return notices.filter(Boolean).map((notice) => (
        <p key={String(notice)} role="status" className={noticeClass}>
            {notice}
        </p>
    ));
}

type Column = { name: string; className?: string; read: (item: Item) => string };

const DATE: Column = { name: text.workedOn, className: 'tabular-nums', read: (item) => date(item.worked_on) };
const TEXTS: Column[] = [
    { name: text.description, className: 'break-words', read: (item) => item.description },
    { name: text.case, read: (item) => item.case_label ?? '—' },
];
const TIME: Column[] = [
    {
        name: text.bandRate,
        className: 'tabular-nums',
        read: ({ band, rate_cents: rate }) => [band ?? '—', rate && `${money(rate)}/h`].filter(Boolean).join(' · '),
    },
    {
        name: text.hours,
        className: 'text-right tabular-nums',
        read: ({ minutes }) => (minutes === null ? '—' : hours(minutes)),
    },
];
const AMOUNT: Column = {
    name: text.amount,
    className: 'text-right whitespace-nowrap tabular-nums',
    read: ({ amount_cents: cents }) => (cents === null ? '—' : money(cents)),
};

/** Dates, rates and hours have columns only when a line has them. */
const columnsOf = (items: Item[]) =>
    items.some(({ minutes }) => minutes !== null) ? [DATE, ...TEXTS, ...TIME, AMOUNT] : [...TEXTS, AMOUNT];

function ServicesTable({ items }: { items: Item[] }) {
    const columns = columnsOf(items);
    return (
        <div className="overflow-x-auto" role="region" aria-label={text.services} tabIndex={0}>
            <table className="w-full border-collapse text-sm">
                <thead>
                    <tr>
                        {columns.map(({ name, className }) => (
                            <th key={name} scope="col" className={cn(th, className)}>
                                {name}
                            </th>
                        ))}
                    </tr>
                </thead>
                <tbody>
                    {items.map((item, index) => (
                        <tr key={index}>
                            {columns.map(({ name, className, read }) => (
                                <td key={name} className={cn(td, className)}>
                                    {read(item)}
                                </td>
                            ))}
                        </tr>
                    ))}
                </tbody>
            </table>
        </div>
    );
}

function HowToPay({ payment, firm }: { payment: Payment; firm: Party }) {
    const { bank_code: bank, branch, account_number: account, pix_key: key, pix_key_kind: kind } = payment;
    return (
        <section
            aria-labelledby="payment-title"
            className="mt-6 break-inside-avoid rounded-control border border-border-strong p-4 print:border-black"
        >
            <h2 id="payment-title" className="font-serif text-xl">
                {invoiceDocumentText.howToPay}
            </h2>
            {key && (
                <p className="break-all">
                    {invoiceDocumentText.pix(kind ?? '')}: <strong>{key}</strong>
                </p>
            )}
            {bank && branch && account && <p>{invoiceDocumentText.bank(bank, branch, account)}</p>}
            <p>
                {invoiceDocumentText.holder}: {firm.name}
            </p>
        </section>
    );
}

/** An old invoice has PIS, COFINS and CSLL in one amount. */
function ContributionRow({ invoice }: { invoice: Invoice }) {
    if (invoice.csrf_cents !== '0') return <Row label={text.csrfWithheld} value={`− ${money(invoice.csrf_cents)}`} />;
    if (invoice.csll_cents === null || invoice.legacy_tax_rules || invoice.is_exempt) return null;
    return <Row label={text.csllWithheld} value={`− ${money(invoice.csll_cents)}`} />;
}

function TaxSummary({ invoice }: { invoice: Invoice }) {
    const typed = invoice.typed_withheld_cents ?? null;
    return (
        <section aria-labelledby="tax-summary-title" className="mt-6 ml-auto max-w-[420px]">
            <h2 id="tax-summary-title" className="font-serif text-xl">
                {text.taxSummary}
            </h2>
            <dl>
                <Row label={text.feeGrossAmount} value={money(invoice.gross_cents)} />
                {invoice.irrf_cents !== null && !invoice.is_exempt && (
                    <Row
                        label={text.irrfWithheld(invoice.irrf_rate_bps ?? 150)}
                        value={`− ${money(invoice.irrf_cents)}`}
                    />
                )}
                <ContributionRow invoice={invoice} />
                {typed !== null && (
                    <Row
                        label={invoiceDocumentText.typed[invoice.typed_withheld_kind ?? 'unknown']}
                        value={`− ${money(typed)}`}
                    />
                )}
                <Row label={text.issWithheld} value={`− ${money(invoice.iss_cents)}`} />
                <Row label={text.reimbursementSubtotalAmount} value={money(invoice.expense_cents)} />
                {invoice.status === 'cancelada' ? (
                    <Row label={text.noAmountDue} value="R$ 0,00" strong />
                ) : (
                    <Row label={text.netAmount} value={money(invoice.net_cents)} strong />
                )}
            </dl>
        </section>
    );
}

/** Client-facing invoice: semantic tokens on screen, a plain black-on-white page on paper in either theme. */
export default function InvoiceClientPage({ invoice, items, parties, payment }: ClientPageProps) {
    const documentLabel = invoice.autonomous ? text.receipt : text.invoice;
    return (
        <main className="invoice-print mx-auto my-8 max-w-[860px] bg-surface p-6 font-sans text-foreground print:bg-white print:text-black">
            <Head title={`${documentLabel} ${invoice.number ?? ''}`} />
            <style>{PRINT_CSS}</style>
            {invoice.status === 'cancelada' && (
                <div className="cancel-watermark text-danger" aria-hidden="true">
                    {text.invoiceCanceled}
                </div>
            )}
            <p className="print-hide mb-4">
                <a
                    className={buttonClasses('secondary')}
                    href={`/erp/financeiro/faturamento/${invoice.id}/cliente.pdf`}
                >
                    {text.downloadPdf}
                </a>
            </p>
            <InvoiceHeader invoice={invoice} documentLabel={documentLabel} parties={parties} />
            <InvoiceNotices invoice={invoice} />
            <section aria-labelledby="services-title">
                <h2 id="services-title" className="font-serif text-xl">
                    {text.services}
                </h2>
                {invoice.total_minutes > 0 && <p>{text.totalHours(hours(invoice.total_minutes))}</p>}
                <ServicesTable items={items} />
            </section>
            <TaxSummary invoice={invoice} />
            {payment && <HowToPay payment={payment} firm={parties.firm} />}
            {invoice.nsfe_number && (
                <p className="mt-4">
                    {text.nsfeNumberPrint(invoice.nsfe_number)} · {date(invoice.nsfe_issued_on)}
                </p>
            )}
        </main>
    );
}

function Row({ label, value, strong = false }: { label: string; value: string; strong?: boolean }) {
    return (
        <div
            className={`flex justify-between gap-4 border-b border-border py-[7px] print:border-black/20 ${strong ? 'font-bold' : 'font-normal'}`}
        >
            <dt>{label}</dt>
            <dd className="whitespace-nowrap tabular-nums">{value}</dd>
        </div>
    );
}
