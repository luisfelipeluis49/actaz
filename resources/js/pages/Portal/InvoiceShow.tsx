import { Link } from '@inertiajs/react';

import { documentLabel, InvoiceDocument, type InvoiceDocumentProps } from '../../components/finance/InvoiceDocument';
import { buttonClasses, Card } from '../../components/ui';
import { invoicingText } from '../../i18n/invoicing';
import { portalStrings } from '../../i18n/portal';
import PortalLayout from '../../layouts/PortalLayout';

type Props = InvoiceDocumentProps & { firm: { name: string }; contact_name: string; pdf_url: string };

/** The invoice the firm sends, in the portal of its client. */
export default function PortalInvoiceShow({ firm, contact_name, pdf_url, ...document }: Props) {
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
            <Card className="invoice-print p-4 sm:p-6 print:border-0 print:bg-white print:text-black print:shadow-none">
                <InvoiceDocument {...document} />
            </Card>
        </PortalLayout>
    );
}
