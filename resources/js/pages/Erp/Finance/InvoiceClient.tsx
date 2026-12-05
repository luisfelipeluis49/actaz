import { Head } from '@inertiajs/react';
import type { CSSProperties } from 'react';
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
    irrf_cents: string;
    csrf_cents: string;
    csrf_cumulative_cents: string;
    iss_cents: string;
    net_cents: string;
    nsfe_number: string | null;
    nsfe_issued_on: string | null;
    public_body_payer: boolean;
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
    band_code: string | null;
    rate_cents: string | null;
    member_name?: string | null;
};

const money = (value: string) => formatFinanceCents(value);
const date = (value: string | null) => (value ? value.split('-').reverse().join('/') : '—');
const hours = (minutes: number) => `${Math.floor(minutes / 60)}:${String(minutes % 60).padStart(2, '0')}`;
const styles: CSSProperties = {
    maxWidth: 860,
    margin: '32px auto',
    padding: 24,
    fontFamily: 'Arial,sans-serif',
    color: '#172033',
};

export default function InvoiceClientPage({ invoice, items }: { invoice: Invoice; items: Item[] }) {
    const documentLabel = invoice.autonomous ? text.receipt : text.invoice;
    return (
        <main style={styles} className="invoice-print">
            <Head title={`${documentLabel} ${invoice.number ?? ''}`} />
            <style>{`@media print{body{background:#fff!important}.invoice-print{max-width:none!important;margin:0!important;padding:0!important}.print-hide{display:none!important}*{-webkit-print-color-adjust:exact;print-color-adjust:exact}}.cancel-watermark{position:fixed;inset:0;display:grid;place-items:center;pointer-events:none;z-index:10;color:#b91c1c;opacity:.14;font-size:clamp(4rem,18vw,12rem);font-weight:900;transform:rotate(-24deg)}`}</style>
            {invoice.status === 'cancelada' && (
                <div className="cancel-watermark" aria-hidden="true">
                    {text.invoiceCanceled}
                </div>
            )}
            <header style={{ borderBottom: '2px solid #1e293b', paddingBottom: 20, marginBottom: 24 }}>
                <p>{text.clientDocument}</p>
                <h1 style={{ fontSize: 28, margin: '8px 0' }}>
                    {documentLabel} {invoice.number}
                </h1>
                {invoice.status === 'cancelada' && (
                    <p role="status" style={{ color: '#b91c1c', fontWeight: 800 }}>
                        {text.invoiceCanceled}
                    </p>
                )}
                <p>{invoice.description}</p>
                <p>
                    {text.issue}: {date(invoice.issued_on)} · {text.due}: {date(invoice.due_on)}
                </p>
            </header>

            {invoice.public_body_payer && (
                <p role="status" style={{ padding: 12, background: '#fff7ed', color: '#9a3412' }}>
                    {text.publicPayerClientNotice}
                </p>
            )}
            {invoice.autonomous && (
                <p role="status" style={{ padding: 12, background: '#fff7ed', color: '#9a3412' }}>
                    {text.rpaLabel}
                </p>
            )}
            {invoice.simples_nacional && (
                <p role="status" style={{ padding: 12, background: '#fff7ed', color: '#9a3412' }}>
                    {text.simpleDeclarationNotice}
                </p>
            )}
            {!invoice.autonomous && !invoice.nsfe_number && (
                <p role="status" style={{ padding: 12, background: '#fff7ed', color: '#9a3412' }}>
                    {text.cityTaxNotice}
                </p>
            )}

            <section aria-labelledby="services-title">
                <h2 id="services-title" style={{ fontSize: 18 }}>
                    {text.services}
                </h2>
                <p>{text.totalHours(hours(invoice.total_minutes))}</p>
                <div style={{ overflowX: 'auto' }} role="region" aria-label={text.services} tabIndex={0}>
                    <table style={{ width: '100%', borderCollapse: 'collapse' }}>
                        <thead>
                            <tr>
                                <th scope="col" style={th}>
                                    {text.workedOn}
                                </th>
                                <th scope="col" style={th}>
                                    {text.description}
                                </th>
                                <th scope="col" style={th}>
                                    {text.case}
                                </th>
                                <th scope="col" className="print-hide" style={th}>
                                    {text.member}
                                </th>
                                <th scope="col" style={th}>
                                    {text.bandRate}
                                </th>
                                <th scope="col" style={{ ...th, textAlign: 'right' }}>
                                    {text.hours}
                                </th>
                                <th scope="col" style={{ ...th, textAlign: 'right' }}>
                                    {text.amount}
                                </th>
                            </tr>
                        </thead>
                        <tbody>
                            {items.map((item, index) => (
                                <tr key={index}>
                                    <td style={td}>{date(item.worked_on)}</td>
                                    <td style={td}>
                                        {item.kind === 'subtotal'
                                            ? text.subtotalByBand
                                            : item.kind === 'tempo'
                                              ? text.legalServices
                                              : item.description}
                                    </td>
                                    <td style={td}>{item.case_label ?? '—'}</td>
                                    <td className="print-hide" style={td}>
                                        {item.masked ? '—' : (item.member_name ?? '—')}
                                    </td>
                                    <td style={td}>
                                        {item.band_code ?? '—'}
                                        {item.rate_cents ? ` · ${money(item.rate_cents)}/h` : ''}
                                    </td>
                                    <td style={{ ...td, textAlign: 'right' }}>
                                        {item.minutes === null
                                            ? '—'
                                            : `${Math.floor(item.minutes / 60)}:${String(item.minutes % 60).padStart(2, '0')}`}
                                    </td>
                                    <td style={{ ...td, textAlign: 'right' }}>
                                        {item.amount_cents === null ? '—' : money(item.amount_cents)}
                                    </td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                </div>
            </section>

            <section aria-labelledby="tax-summary-title" style={{ maxWidth: 420, margin: '24px 0 0 auto' }}>
                <h2 id="tax-summary-title" style={{ fontSize: 18 }}>
                    {text.taxSummary}
                </h2>
                <dl>
                    <Row label={text.feeGrossAmount} value={money(invoice.gross_cents)} />
                    <Row label={text.irrfWithheld} value={`− ${money(invoice.irrf_cents)}`} />
                    <Row label={text.csrfMonthly} value={money(invoice.csrf_cumulative_cents)} />
                    <Row label={text.csrfThisInvoice} value={`− ${money(invoice.csrf_cents)}`} />
                    <Row label={text.issWithheld} value={`− ${money(invoice.iss_cents)}`} />
                    <Row label={text.reimbursementSubtotalAmount} value={money(invoice.expense_cents)} />
                    {invoice.status === 'cancelada' ? (
                        <Row label={text.noAmountDue} value="R$ 0,00" strong />
                    ) : (
                        <Row label={text.netAmount} value={money(invoice.net_cents)} strong />
                    )}
                </dl>
            </section>

            {invoice.nsfe_number && (
                <p>
                    {text.nsfeNumberPrint(invoice.nsfe_number)} · {date(invoice.nsfe_issued_on)}
                </p>
            )}
        </main>
    );
}

const th: CSSProperties = { textAlign: 'left', borderBottom: '1px solid #94a3b8', padding: 8 };
const td: CSSProperties = { padding: 8, borderBottom: '1px solid #e2e8f0' };

function Row({ label, value, strong = false }: { label: string; value: string; strong?: boolean }) {
    return (
        <div
            style={{
                display: 'flex',
                justifyContent: 'space-between',
                gap: 16,
                padding: '7px 0',
                borderBottom: '1px solid #e2e8f0',
                fontWeight: strong ? 700 : 400,
            }}
        >
            <dt>{label}</dt>
            <dd>{value}</dd>
        </div>
    );
}
