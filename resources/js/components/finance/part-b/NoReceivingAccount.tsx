import { Link } from '@inertiajs/react';

import { invoiceDocumentText as text } from '../../../i18n/invoice-document';
import { LEDGER_URL } from './ledger-types';
import { Notice } from './Notice';

/** Said before an invoice is issued: it would not tell the client where to pay. */
export function NoReceivingAccount({ isAdmin }: { isAdmin: boolean }) {
    return (
        <Notice role="status" tone="warning">
            {text.noAccount}{' '}
            {isAdmin ? (
                <>
                    {text.noAccountAdmin}{' '}
                    <Link className="ax-focus-ring font-semibold underline" href={LEDGER_URL}>
                        {text.openAccounts}
                    </Link>
                </>
            ) : (
                text.noAccountOther
            )}
        </Notice>
    );
}
