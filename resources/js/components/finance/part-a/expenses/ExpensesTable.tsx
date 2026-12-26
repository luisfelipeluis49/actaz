import { Link } from '@inertiajs/react';
import { Fragment, useState } from 'react';

import {
    Badge,
    Button,
    cn,
    DateBlock,
    Menu,
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeaderCell,
    TableRow,
} from '../../../ui';
import { CaseReference } from '../../part-b/CaseReference';
import { shortDate } from '../../part-b/dates';
import { money } from '../../part-b/money';
import { NameCell } from '../../part-b/NameCell';
import { ExpenseDetails } from './ExpenseDetails';
import { type Account, type Expense, isChargeable, isEditable, isPaidByClient, stateOf } from './types';

/** What the person asked to do with an expense: each one is a dialog. */
export type ExpenseTask = 'edit' | 'charge' | 'cancel';

export type ExpensesTableProps = {
    expenses: Expense[];
    accounts: Account[];
    canManage: boolean;
    canLog: boolean;
    /** Case and client of each row; left out when the whole page is about one case. */
    showCase: boolean;
    onTask: (task: ExpenseTask, expense: Expense) => void;
};

type RowProps = Omit<ExpensesTableProps, 'expenses' | 'accounts'> & {
    expense: Expense;
    opened: boolean;
    onToggle: () => void;
};

function Name({ expense }: { expense: Expense }) {
    const context = [expense.category_name, expense.supplier].filter(Boolean).join(' · ');
    return (
        <NameCell>
            <p className="line-clamp-2 font-medium min-[1400px]:line-clamp-1" title={expense.description}>
                {expense.description}
            </p>
            <p className="mt-0.5 truncate text-xs text-foreground-muted" title={context}>
                {context}
            </p>
        </NameCell>
    );
}

function CaseAndClient({ expense }: { expense: Expense }) {
    const { legal_case_id: id, case_reference: reference, contact_name: client } = expense;
    return (
        <TableCell className="max-w-48 min-[1400px]:max-w-60 2xl:max-w-80">
            {client && (
                <p className="truncate" title={client}>
                    {client}
                </p>
            )}
            <p className={cn('truncate text-xs text-foreground-muted', client && 'mt-0.5')} title={reference}>
                {id === null ? (
                    <CaseReference text={reference} />
                ) : (
                    <Link
                        href={`/erp/juridico/cases/${id}`}
                        className="ax-focus-ring rounded-sm underline-offset-4 hover:text-foreground hover:underline"
                    >
                        <CaseReference text={reference} />
                    </Link>
                )}
            </p>
        </TableCell>
    );
}

function State({ expense }: { expense: Expense }) {
    const { label, tone } = stateOf(expense);
    const payer = isPaidByClient(expense) ? 'Cliente' : 'Escritório';
    const paid = expense.paid_on ? `${payer}, em ${shortDate(expense.paid_on, expense.incurred_on)}` : null;
    return (
        <TableCell className="whitespace-nowrap">
            <Badge tone={tone}>{label}</Badge>
            {paid && <p className="mt-1 text-xs text-foreground-muted tabular-nums">{paid}</p>}
        </TableCell>
    );
}

function Clip() {
    return (
        <svg
            aria-hidden="true"
            viewBox="0 0 24 24"
            className="size-4"
            fill="none"
            stroke="currentColor"
            strokeWidth="1.9"
            strokeLinecap="round"
            strokeLinejoin="round"
        >
            <path d="m19.5 11.5-7.4 7.4a4.6 4.6 0 0 1-6.5-6.5l7.8-7.8a3.1 3.1 0 0 1 4.4 4.4l-7.6 7.6a1.5 1.5 0 0 1-2.2-2.2l6.8-6.8" />
        </svg>
    );
}

/** The receipts are the way into the row: attach the first one, or see those there are. */
function ReceiptCell({ expense, canLog, opened, onToggle }: RowProps) {
    const { receipt_count: count } = expense;
    if (count === 0 && !(canLog && isEditable(expense))) {
        return <TableCell className="text-foreground-muted">Nenhum</TableCell>;
    }
    const files = count === 1 ? '1 arquivo' : `${count} arquivos`;
    return (
        <TableCell className="py-2">
            <Button
                size="sm"
                variant={count === 0 ? 'secondary' : 'ghost'}
                leadingIcon={count > 0 && <Clip />}
                aria-expanded={opened}
                aria-label={`${count === 0 ? 'Anexar comprovante' : files} de ${expense.description}`}
                onClick={onToggle}
            >
                {count === 0 ? 'Anexar' : files}
            </Button>
        </TableCell>
    );
}

function RowMenu({ expense, opened, canLog, canManage, onTask, onToggle }: RowProps) {
    const editable = canLog && isEditable(expense);
    return (
        <Menu
            label={`Ações de ${expense.description}`}
            items={[
                { label: opened ? 'Ocultar detalhes' : 'Ver detalhes', onSelect: onToggle },
                editable && { label: 'Editar', onSelect: () => onTask('edit', expense) },
                canManage &&
                    isChargeable(expense) &&
                    expense.receipt_count > 0 && {
                        label: 'Cobrar do cliente',
                        onSelect: () => onTask('charge', expense),
                    },
                editable && {
                    label: 'Cancelar despesa',
                    tone: 'danger',
                    separated: true,
                    onSelect: () => onTask('cancel', expense),
                },
            ]}
        />
    );
}

function ExpenseRow(props: RowProps) {
    const { expense } = props;
    const cancelled = expense.status === 'cancelada';
    return (
        <TableRow className={cn(cancelled && 'text-foreground-muted')}>
            <TableCell className="pr-0">
                <DateBlock date={expense.incurred_on} />
            </TableCell>
            <Name expense={expense} />
            {props.showCase && <CaseAndClient expense={expense} />}
            <TableCell
                className={cn('text-right font-medium whitespace-nowrap tabular-nums', cancelled && 'line-through')}
            >
                {money(expense.amount_cents)}
            </TableCell>
            <State expense={expense} />
            <ReceiptCell {...props} />
            <TableCell className="py-2 text-right">
                <RowMenu {...props} />
            </TableCell>
        </TableRow>
    );
}

function Head({ showCase }: { showCase: boolean }) {
    return (
        <TableHead>
            <tr>
                <TableHeaderCell className="pr-0">Data</TableHeaderCell>
                <TableHeaderCell>Despesa</TableHeaderCell>
                {showCase && <TableHeaderCell>Cliente e processo</TableHeaderCell>}
                <TableHeaderCell className="text-right">Valor</TableHeaderCell>
                <TableHeaderCell>Situação</TableHeaderCell>
                <TableHeaderCell className="w-32">Comprovante</TableHeaderCell>
                <TableHeaderCell>
                    <span className="sr-only">Ações</span>
                </TableHeaderCell>
            </tr>
        </TableHead>
    );
}

export function ExpensesTable({ expenses, accounts, ...shared }: ExpensesTableProps) {
    const [opened, setOpened] = useState<number | null>(null);
    return (
        <Table
            caption="Despesas de processos, com valor, situação e comprovantes"
            captionHidden
            wrapperClassName="@container"
        >
            <Head showCase={shared.showCase} />
            <TableBody>
                {expenses.map((expense) => {
                    const isOpened = opened === expense.id;
                    const toggle = () => setOpened(isOpened ? null : expense.id);
                    return (
                        <Fragment key={expense.id}>
                            <ExpenseRow {...shared} expense={expense} opened={isOpened} onToggle={toggle} />
                            {isOpened && (
                                <tr>
                                    <td colSpan={shared.showCase ? 7 : 6} className="bg-surface-subtle px-5 py-5">
                                        {/* On a phone the table scrolls sideways: the details stay as wide as the screen. */}
                                        <div className="sticky left-5 w-[calc(100cqw-2.625rem)]">
                                            <ExpenseDetails {...{ expense, accounts, ...shared }} />
                                        </div>
                                    </td>
                                </tr>
                            )}
                        </Fragment>
                    );
                })}
            </TableBody>
        </Table>
    );
}
