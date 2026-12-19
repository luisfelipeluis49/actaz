import { Link } from '@inertiajs/react';

import { formatFinanceCents } from '../../../../i18n/finance-money';
import { TableCell, TableRow } from '../../../ui';
import { ExpenseCancelForm, ExpenseEditForm, OpponentReimbursementForm, ReceiptUploadForm } from './ExpenseRowForms';
import { type Account, type Category, type Expense, funding, statusLabel } from './types';

type RowProps = {
    expense: Expense;
    accounts: Account[];
    categories: Category[];
    canManage: boolean;
    canLog: boolean;
};

const linkClass = 'ax-focus-ring rounded-control text-info underline underline-offset-4';

function DescriptionCell({ expense }: { expense: Expense }) {
    return (
        <TableCell className="min-w-56">
            <p className="font-medium">{expense.description}</p>
            {expense.supplier && <p className="text-sm text-foreground-muted">Fornecedor: {expense.supplier}</p>}
            <p className="mt-1 text-xs text-foreground-muted">
                {expense.category_name} · {funding[expense.funding_state] ?? expense.funding_state}
            </p>
        </TableCell>
    );
}

function CaseCell({ expense }: { expense: Expense }) {
    return (
        <TableCell className="min-w-44">
            {expense.legal_case_id ? (
                <Link className={linkClass} href={`/erp/juridico/cases/${expense.legal_case_id}`}>
                    {expense.case_reference}
                </Link>
            ) : (
                expense.case_reference
            )}
            {expense.contact_name && <p className="text-sm text-foreground-muted">{expense.contact_name}</p>}
        </TableCell>
    );
}

function ReceiptsCell({ expense, canLog, url }: { expense: Expense; canLog: boolean; url: string }) {
    return (
        <TableCell className="min-w-64">
            {canLog &&
                expense.receipts.map((receipt) => (
                    <p key={receipt.id} className="mb-2 text-sm">
                        <a
                            className="ax-focus-ring rounded-control underline underline-offset-4"
                            href={`/erp/financeiro/comprovantes/${receipt.id}`}
                        >
                            {receipt.original_name}
                        </a>
                        <span className="ml-2 text-foreground-muted">{(receipt.size_bytes / 1024).toFixed(0)} KB</span>
                    </p>
                ))}
            {!canLog && expense.receipt_count > 0 && (
                <p className="text-sm text-foreground-muted">{expense.receipt_count} comprovante(s)</p>
            )}
            {canLog && expense.status === 'registrada' && <ReceiptUploadForm expense={expense} url={url} />}
        </TableCell>
    );
}

function ActionsCell({ expense, accounts, categories, canManage, canLog, url }: RowProps & { url: string }) {
    return (
        <TableCell className="min-w-64">
            {canLog && expense.status === 'registrada' && (
                <details>
                    <summary className="ax-focus-ring cursor-pointer rounded-control underline underline-offset-4">
                        Editar ou cancelar
                    </summary>
                    <ExpenseEditForm expense={expense} categories={categories} url={url} />
                    <ExpenseCancelForm expense={expense} url={url} />
                </details>
            )}
            {canManage && expense.status !== 'cancelada' && (
                <OpponentReimbursementForm expense={expense} accounts={accounts} url={url} />
            )}
        </TableCell>
    );
}

/** One expense: details, receipts and the per-row edit/cancel/reimbursement forms. */
export function ExpenseRow(props: RowProps) {
    const { expense } = props;
    const url = `/erp/financeiro/despesas/${expense.id}`;
    return (
        <TableRow>
            <DescriptionCell expense={expense} />
            <TableCell className="whitespace-nowrap tabular-nums">
                {expense.incurred_on.split('-').reverse().join('/')}
            </TableCell>
            <TableCell className="font-medium whitespace-nowrap tabular-nums">
                {formatFinanceCents(expense.amount_cents)}
            </TableCell>
            <CaseCell expense={expense} />
            <TableCell className="whitespace-nowrap">{statusLabel[expense.status] ?? expense.status}</TableCell>
            <ReceiptsCell expense={expense} canLog={props.canLog} url={url} />
            <ActionsCell {...props} url={url} />
        </TableRow>
    );
}
