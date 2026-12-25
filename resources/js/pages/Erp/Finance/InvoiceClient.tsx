import { Head } from '@inertiajs/react';

import { documentLabel, InvoiceDocument, type InvoiceDocumentProps } from '../../../components/finance/InvoiceDocument';
import { InvoicePortalChoice, type PortalChoice } from '../../../components/finance/InvoicePortalChoice';
import { buttonClasses } from '../../../components/ui';
import { invoicingText as text } from '../../../i18n/invoicing';

type ClientPageProps = InvoiceDocumentProps & {
    pdf_url: string;
    /** Whether the client sees it in the portal; absent for who may only read finance. */
    portal?: PortalChoice | null;
};

/** The client's invoice with what the firm can do with it, which is not printed. */
export default function InvoiceClientPage({ pdf_url, portal, ...document }: ClientPageProps) {
    const { invoice } = document;
    return (
        <main className="invoice-print mx-auto my-8 max-w-[860px] bg-surface p-6 font-sans text-foreground print:bg-white print:text-black">
            <Head title={`${documentLabel(invoice)} ${invoice.number ?? ''}`} />
            <div className="print-hide mb-6 space-y-3">
                <a className={buttonClasses('secondary')} href={pdf_url}>
                    {text.downloadPdf}
                </a>
                {portal && <InvoicePortalChoice portal={portal} />}
            </div>
            <InvoiceDocument {...document} />
        </main>
    );
}
