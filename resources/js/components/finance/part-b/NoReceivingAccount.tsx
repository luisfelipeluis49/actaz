import { Link } from '@inertiajs/react';

import { invoiceDocumentText as text } from '../../../i18n/invoice-document';
import { LEDGER_URL } from './ledger-types';
import { Notice } from './Notice';

/** Whether the account that the firm chose can be on an invoice. */
export type ReceivingState = 'ready' | 'not_chosen' | 'holds_client_money' | 'unreadable';

type Props = { state: Exclude<ReceivingState, 'ready'>; isAdmin: boolean };

const reasons = { not_chosen: text.noAccount, holds_client_money: text.clientMoney, unreadable: text.lostAccount };

/** Said before an invoice is issued: it would not tell the client where to pay. */
export function NoReceivingAccount({ state, isAdmin }: Props) {
    return (
        <Notice role="status" tone="warning">
            {reasons[state]}{' '}
            {isAdmin ? (
                <>
                    {state === 'unreadable' ? text.lostAccountAdmin : text.noAccountAdmin}{' '}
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
