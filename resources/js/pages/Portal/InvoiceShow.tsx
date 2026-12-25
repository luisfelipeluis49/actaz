import { Link } from '@inertiajs/react';

import { documentLabel, InvoiceDocument, type InvoiceDocumentProps } from '../../components/finance/InvoiceDocument';
import { type InvoiceState, InvoiceStateBadge } from '../../components/portal/InvoiceStateBadge';
import { buttonClasses, Card } from '../../components/ui';
import { formatFinanceCents } from '../../i18n/finance-money';
import { invoicingText } from '../../i18n/invoicing';
import { portalStrings } from '../../i18n/portal';
import PortalLayout from '../../layouts/PortalLayout';

type Standing = { state: InvoiceState; open_cents: string | null };

type Props = InvoiceDocumentProps & {
    firm: { name: string };
    contact_name: string;
    pdf_url: string;
    standing: Standing | null;
};

/** Beside the document, which stays as the firm issued it. */
function StandingLine({ standing }: { standing: Standing }) {
    return (
        <p className="print-hide mb-4 flex flex-wrap items-center gap-x-3 gap-y-1 text-sm text-foreground">
            <InvoiceStateBadge state={standing.state} />
            {standing.open_cents && (
                <span className="tabular-nums">
                    {portalStrings.invoices.stillOpen}: {formatFinanceCents(standing.open_cents)}
                </span>
            )}
        </p>
    );
}

/** The invoice the firm sends, in the portal of its client. */
export default function PortalInvoiceShow({ firm, contact_name, pdf_url, standing, ...document }: Props) {
    const title = `${documentLabel(document.invoice)} ${document.invoice.number ?? ''}`;
    return (
        <PortalLayout title={title} firmName={firm.name} authenticated contactName={contact_name}>
            <div className="print-hide mb-4 flex flex-wrap items-center justify-between gap-3">
                <Link
                    href="/portal/faturas"
                    className="ax-focus-ring rounded-control text-sm font-medium text-foreground underline underline-offset-2 hover:no-underline"
                >
                    ← {portalStrings.invoices.back}
                </Link>
                <a href={pdf_url} className={buttonClasses('secondary')}>
                    {invoicingText.downloadPdf}
                </a>
            </div>
            {standing && <StandingLine standing={standing} />}
            <Card className="invoice-print p-4 sm:p-6 print:border-0 print:bg-white print:text-black print:shadow-none">
                <InvoiceDocument {...document} />
            </Card>
        </PortalLayout>
    );
}
