import { Link } from '@inertiajs/react';

import { Lively } from '../../../motion';
import { Button } from '../../../ui';
import { fileSize } from '../../part-b/forms/FileDrop';
import { money } from '../../part-b/money';
import { OpponentPayment } from './OpponentPayment';
import { ReceiptUpload } from './ReceiptUpload';
import {
    type Account,
    type Expense,
    isChargeable,
    isEditable,
    isPaidByClient,
    outstandingCents,
    type Receipt,
} from './types';

type DetailsProps = {
    expense: Expense;
    accounts: Account[];
    canManage: boolean;
    canLog: boolean;
    onTask: (task: 'charge', expense: Expense) => void;
};

const HEADING = 'text-xs font-medium text-foreground-muted';
const LINK = 'ax-focus-ring rounded-sm font-medium text-foreground underline underline-offset-4';

function File({ receipt }: { receipt: Receipt }) {
    return (
        <li className="flex min-h-9 items-center justify-between gap-4 border-b border-border py-1.5 text-sm">
            {/* A file: the browser downloads it, so it is not a visit. */}
            <a href={`/erp/financeiro/comprovantes/${receipt.id}`} className={`${LINK} min-w-0 truncate`}>
                {receipt.original_name}
            </a>
            <span className="shrink-0 text-xs text-foreground-muted tabular-nums">{fileSize(receipt.size_bytes)}</span>
        </li>
    );
}

function Receipts({ expense, canLog }: Pick<DetailsProps, 'expense' | 'canLog'>) {
    const { receipts, receipt_count: count } = expense;
    return (
        <section aria-label="Comprovantes" className="min-w-0">
            <p className={HEADING}>Comprovantes</p>
            {canLog && receipts.length > 0 && (
                <Lively as="ul" className="mt-1">
                    {receipts.map((receipt) => (
                        <File key={receipt.id} receipt={receipt} />
                    ))}
                </Lively>
            )}
            {!canLog && count > 0 && (
                <p className="mt-2 text-sm">{count === 1 ? '1 arquivo guardado.' : `${count} arquivos guardados.`}</p>
            )}
            {canLog && isEditable(expense) && <ReceiptUpload expense={expense} />}
            {count === 0 && !(canLog && isEditable(expense)) && (
                <p className="mt-2 text-sm text-foreground-muted">Nenhum comprovante anexado.</p>
            )}
        </section>
    );
}

function Amounts({ expense }: { expense: Expense }) {
    const items = [
        ['Pago pelo escritório', expense.amount_cents],
        ['Pago pela parte contrária', expense.opponent_reimbursed_cents],
        ['Falta receber', outstandingCents(expense)],
    ];
    return (
        <dl className="mt-2 grid grid-cols-3 gap-4">
            {items.map(([label, cents]) => (
                <div key={label}>
                    <dt className="text-xs text-foreground-muted">{label}</dt>
                    <dd className="mt-0.5 text-sm font-medium tabular-nums">{money(cents)}</dd>
                </div>
            ))}
        </dl>
    );
}

/** What comes next for the money of this expense, in words. */
function NextStep({ expense, canManage, onTask }: Omit<DetailsProps, 'accounts' | 'canLog'>) {
    const { status, contact_id: client, receipt_count: receipts } = expense;
    if (status === 'em_reembolso') {
        return (
            <p className="w-full">
                Cobrada do cliente em{' '}
                <Link
                    href={`/erp/financeiro/titulos?kind=receber${client ? `&contact_id=${client}` : ''}`}
                    className={LINK}
                >
                    uma conta a receber
                </Link>
                .
            </p>
        );
    }
    if (isPaidByClient(expense)) {
        return (
            <p className="w-full">
                O cliente pagou. O que a parte contrária devolver fica em valores de terceiros, para repasse.
            </p>
        );
    }
    if (!isChargeable(expense) || !canManage) return null;
    if (receipts === 0) return <p className="w-full">Anexe o comprovante para cobrar do cliente.</p>;
    return (
        <Button size="sm" variant="secondary" onClick={() => onTask('charge', expense)}>
            Cobrar do cliente
        </Button>
    );
}

function Refund({ expense, accounts, canManage, onTask }: Omit<DetailsProps, 'canLog'>) {
    return (
        <section aria-label="Reembolso" className="min-w-0">
            <p className={HEADING}>Reembolso</p>
            {!isPaidByClient(expense) && <Amounts expense={expense} />}
            <div className="mt-3 flex flex-wrap items-center gap-x-2 gap-y-3 text-sm">
                <NextStep {...{ expense, canManage, onTask }} />
                {canManage && expense.status !== 'cancelada' && (
                    <div className="has-[[role=group]]:w-full">
                        <OpponentPayment expense={expense} accounts={accounts} />
                    </div>
                )}
            </div>
        </section>
    );
}

/** The opened part of a row: its receipts on one side, how the money comes back on the other. */
export function ExpenseDetails({ expense, accounts, canManage, canLog, onTask }: DetailsProps) {
    return (
        <div className="grid gap-x-10 gap-y-6 lg:grid-cols-2">
            <Receipts expense={expense} canLog={canLog} />
            <Refund {...{ expense, accounts, canManage, onTask }} />
        </div>
    );
}
