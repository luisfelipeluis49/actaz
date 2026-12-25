import { Link } from '@inertiajs/react';

import { InvoiceStateBadge, type InvoiceState } from '../../components/portal/InvoiceStateBadge';
import { buttonClasses, Card } from '../../components/ui';
import { formatIsoDateBR } from '../../i18n/cases';
import { formatFinanceCents } from '../../i18n/finance-money';
import { portalStrings } from '../../i18n/portal';
import PortalLayout from '../../layouts/PortalLayout';

const strings = portalStrings.invoices;

interface InvoiceRow {
    public_id: string;
    number: string | null;
    issued_on: string | null;
    due_on: string | null;
    net_cents: string;
    state: InvoiceState;
    /** What is left of an invoice that is paid in part. */
    open_cents: string | null;
}

interface Props {
    firm: { name: string };
    contact_name: string;
    invoices: InvoiceRow[];
}

function InvoiceCard({ invoice }: { invoice: InvoiceRow }) {
    const number = invoice.number ?? '';
    const facts = [
        [strings.issued, formatIsoDateBR(invoice.issued_on)],
        [strings.due, formatIsoDateBR(invoice.due_on)],
        [strings.amount, formatFinanceCents(invoice.net_cents)],
        ...(invoice.open_cents ? [[strings.stillOpen, formatFinanceCents(invoice.open_cents)]] : []),
    ];
    return (
        <Card as="article" className="p-5">
            <div className="flex flex-wrap items-center justify-between gap-4">
                <h2 className="font-serif text-xl leading-tight text-foreground">{strings.number(number)}</h2>
                <InvoiceStateBadge state={invoice.state} />
            </div>
            <div className="mt-3 flex flex-wrap items-end justify-between gap-4">
                <dl className="flex flex-wrap gap-x-8 gap-y-2 text-sm">
                    {facts.map(([label, value]) => (
                        <div key={label}>
                            <dt className="text-xs text-foreground-muted">{label}</dt>
                            <dd className="font-medium text-foreground tabular-nums">{value}</dd>
                        </div>
                    ))}
                </dl>
                <Link
                    href={`/portal/faturas/${invoice.public_id}`}
                    aria-label={strings.openLabel(number)}
                    className={buttonClasses('secondary')}
                >
                    {strings.open}
                </Link>
            </div>
        </Card>
    );
}

export default function PortalInvoices({ firm, contact_name, invoices }: Props) {
    return (
        <PortalLayout title={strings.title} firmName={firm.name} authenticated contactName={contact_name}>
            <div className="space-y-6">
                <div>
                    <h1 className="font-serif text-3xl leading-tight text-foreground">{strings.title}</h1>
                    <p className="mt-1 text-sm text-foreground-muted">{strings.intro}</p>
                </div>
                {invoices.length === 0 ? (
                    <Card className="p-6 text-sm text-foreground-muted">{strings.empty}</Card>
                ) : (
                    <ul className="space-y-4">
                        {invoices.map((invoice) => (
                            <li key={invoice.public_id}>
                                <InvoiceCard invoice={invoice} />
                            </li>
                        ))}
                    </ul>
                )}
            </div>
        </PortalLayout>
    );
}
