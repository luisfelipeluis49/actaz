import { Head } from '@inertiajs/react';

import { buttonClasses } from '../../../components/ui';
import type { TypedKind } from '../../../components/finance/part-b/invoicing-types';
import { formatFinanceCents } from '../../../i18n/finance-money';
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
    public_body_payer: boolean;
    /** The rule of a public payer and what it leaves open. Empty when it was not calculated by one. */
    withholding_notes?: string[];
    irrf_rate_bps?: number;
    legacy_tax_rules?: boolean;
    autonomous: boolean;
    simples_nacional: boolean;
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
    member_name?: string | null;
};

const money = (value: string) => formatFinanceCents(value);
const date = (value: string | null) => (value ? value.split('-').reverse().join('/') : '—');
const hours = (minutes: number) => `${Math.floor(minutes / 60)}:${String(minutes % 60).padStart(2, '0')}`;

const PRINT_CSS = `@media print{body{background:#fff!important}.invoice-print{max-width:none!important;margin:0!important;padding:0!important}.print-hide{display:none!important}*{-webkit-print-color-adjust:exact;print-color-adjust:exact}}.cancel-watermark{position:fixed;inset:0;display:grid;place-items:center;pointer-events:none;z-index:10;opacity:.14;font-size:clamp(4rem,18vw,12rem);font-weight:900;transform:rotate(-24deg)}`;
const th = 'border-b border-border-strong p-2 text-left font-semibold print:border-black';
const td = 'border-b border-border p-2 print:border-black/20';
const noticeClass =
    'my-3 rounded-control bg-warning-subtle p-3 text-warning-emphasis print:border print:border-black print:bg-white print:text-black';

function InvoiceHeader({ invoice, documentLabel }: { invoice: Invoice; documentLabel: string }) {
    return (
        <header className="mb-6 border-b-2 border-foreground pb-5 print:border-black">
            <p>{text.clientDocument}</p>
            <h1 className="my-2 font-serif text-3xl">
                {documentLabel} {invoice.number}
            </h1>
            {invoice.status === 'cancelada' && (
                <p role="status" className="font-extrabold text-danger print:text-black">
                    {text.invoiceCanceled}
                </p>
            )}
            <p>{invoice.description}</p>
            <p className="tabular-nums">
                {text.issue}: {date(invoice.issued_on)} · {text.due}: {date(invoice.due_on)}
            </p>
        </header>
    );
}

/** Where the federal withholding came from, when ActaZ did not calculate it. */
function federalNotice(invoice: Invoice): string | null {
    const { contributions, publicBody, receipt } = text.typedWithholding;
    if (invoice.typed_withheld_kind)
        return { contribuicoes: contributions, orgao_publico: publicBody, recibo: receipt }[
            invoice.typed_withheld_kind
        ];
    return invoice.csll_cents === null ? text.contributionsNotCalculated : null;
}

function InvoiceNotices({ invoice }: { invoice: Invoice }) {
    const federal = federalNotice(invoice);
    const notes = invoice.withholding_notes ?? [];
    return (
        <>
            {notes.map((note) => (
                <p key={note} role="status" className={noticeClass}>
                    {note}
                </p>
            ))}
            {invoice.public_body_payer && notes.length === 0 && (
                <p role="status" className={noticeClass}>
                    {invoice.legacy_tax_rules ? text.publicPayerLegacyClientNotice : text.publicPayerClientNotice}
                </p>
            )}
            {federal !== null && (
                <p role="status" className={noticeClass}>
                    {federal}
                </p>
            )}
            {invoice.autonomous && (
                <p role="status" className={noticeClass}>
                    {text.rpaLabel}
                </p>
            )}
            {invoice.simples_nacional && (
                <p role="status" className={noticeClass}>
                    {text.simpleDeclarationNotice}
                </p>
            )}
            {!invoice.autonomous && !invoice.nsfe_number && (
                <p role="status" className={noticeClass}>
                    {text.cityTaxNotice}
                </p>
            )}
        </>
    );
}

function itemLabel(item: Item): string {
    if (item.kind === 'subtotal') return text.subtotalByBand;
    if (item.kind === 'tempo') return text.legalServices;
    return item.description;
}

function ItemRow({ item }: { item: Item }) {
    return (
        <tr>
            <td className={`${td} tabular-nums`}>{date(item.worked_on)}</td>
            <td className={td}>{itemLabel(item)}</td>
            <td className={td}>{item.case_label ?? '—'}</td>
            <td className={`${td} print-hide`}>{item.masked ? '—' : (item.member_name ?? '—')}</td>
            <td className={`${td} tabular-nums`}>
                {item.band ?? '—'}
                {item.rate_cents ? ` · ${money(item.rate_cents)}/h` : ''}
            </td>
            <td className={`${td} text-right tabular-nums`}>
                {item.minutes === null
                    ? '—'
                    : `${Math.floor(item.minutes / 60)}:${String(item.minutes % 60).padStart(2, '0')}`}
            </td>
            <td className={`${td} text-right tabular-nums`}>
                {item.amount_cents === null ? '—' : money(item.amount_cents)}
            </td>
        </tr>
    );
}

function ServicesTable({ items }: { items: Item[] }) {
    return (
        <div className="overflow-x-auto" role="region" aria-label={text.services} tabIndex={0}>
            <table className="w-full border-collapse text-sm">
                <thead>
                    <tr>
                        <th scope="col" className={th}>
                            {text.workedOn}
                        </th>
                        <th scope="col" className={th}>
                            {text.description}
                        </th>
                        <th scope="col" className={th}>
                            {text.case}
                        </th>
                        <th scope="col" className={`${th} print-hide`}>
                            {text.member}
                        </th>
                        <th scope="col" className={th}>
                            {text.bandRate}
                        </th>
                        <th scope="col" className={`${th} text-right`}>
                            {text.hours}
                        </th>
                        <th scope="col" className={`${th} text-right`}>
                            {text.amount}
                        </th>
                    </tr>
                </thead>
                <tbody>
                    {items.map((item, index) => (
                        <ItemRow key={index} item={item} />
                    ))}
                </tbody>
            </table>
        </div>
    );
}

/** An old invoice has PIS, COFINS and CSLL in one amount. */
function ContributionRow({ invoice }: { invoice: Invoice }) {
    if (invoice.csrf_cents !== '0') return <Row label={text.csrfWithheld} value={`− ${money(invoice.csrf_cents)}`} />;
    if (invoice.csll_cents === null || invoice.legacy_tax_rules) return null;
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
                {invoice.irrf_cents !== null && (
                    <Row
                        label={text.irrfWithheld(invoice.irrf_rate_bps ?? 150)}
                        value={`− ${money(invoice.irrf_cents)}`}
                    />
                )}
                <ContributionRow invoice={invoice} />
                {typed !== null && <Row label={text.typedWithholding.row} value={`− ${money(typed)}`} />}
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
export default function InvoiceClientPage({ invoice, items }: { invoice: Invoice; items: Item[] }) {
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
            <InvoiceHeader invoice={invoice} documentLabel={documentLabel} />
            <InvoiceNotices invoice={invoice} />
            <section aria-labelledby="services-title">
                <h2 id="services-title" className="font-serif text-xl">
                    {text.services}
                </h2>
                <p>{text.totalHours(hours(invoice.total_minutes))}</p>
                <ServicesTable items={items} />
            </section>
            <TaxSummary invoice={invoice} />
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
