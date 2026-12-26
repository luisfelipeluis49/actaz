import { Link } from '@inertiajs/react';

import { formatIsoDateBR } from '../../../../i18n/cases';
import { clientFundsText as text } from '../../../../i18n/client-funds';
import { formatFinanceCents } from '../../../../i18n/finance-money.js';
import { Badge, type BadgeTone, Card, TableBody, TableCell, TableRow } from '../../../ui';
import { FinanceTable, HeadRow, rowHeaderClass, SectionTitle } from '../shared';
import { type Balance, type FundStatement, path, type Receipt } from './funds-types';
import { originLabel, statementNumber } from './statement-types';

const money = formatFinanceCents;
const minWidth = 'min-w-[760px]';

/** Client balances held in custody. */
export function BalancesSection({ balances }: { balances: Balance[] }) {
    return (
        <section aria-labelledby="balances-heading" className="space-y-3">
            <SectionTitle id="balances-heading" size="lg">
                {text.balances}
            </SectionTitle>
            {balances.length ? (
                <FinanceTable label={text.tableLabels.balances} minWidth={minWidth}>
                    <HeadRow labels={[text.client, text.tableLabels.receipts, text.tableLabels.clientBalance]} />
                    <TableBody>
                        {balances.map((balance) => (
                            <TableRow key={balance.contact_id}>
                                <th scope="row" className={rowHeaderClass}>
                                    {balance.client_name}
                                </th>
                                <TableCell className="tabular-nums">{balance.receipt_count}</TableCell>
                                <TableCell className="font-semibold tabular-nums">
                                    {money(balance.balance_cents)}
                                </TableCell>
                            </TableRow>
                        ))}
                    </TableBody>
                </FinanceTable>
            ) : (
                <Card className="p-4 text-sm">{text.noBalance}</Card>
            )}
        </section>
    );
}

function deadlineBadge(status: string): { tone: BadgeTone; label: string } {
    if (status === 'critico') return { tone: 'danger', label: text.tableLabels.critical };
    if (status === 'atencao') return { tone: 'warning', label: text.tableLabels.warning };
    if (status === 'repassado') return { tone: 'success', label: text.tableLabels.passedOn };
    return { tone: 'success', label: text.tableLabels.onTime };
}

function ReceiptRow({ receipt }: { receipt: Receipt }) {
    const badge = deadlineBadge(receipt.deadline_status);
    return (
        <TableRow>
            <th scope="row" className={rowHeaderClass}>
                {receipt.client_name}
            </th>
            <TableCell>{receipt.case_reference ?? '—'}</TableCell>
            <TableCell>{originLabel(receipt.origin)}</TableCell>
            <TableCell className="tabular-nums">{formatIsoDateBR(receipt.cleared_on)}</TableCell>
            <TableCell className="tabular-nums">{money(receipt.gross_cents)}</TableCell>
            <TableCell className="tabular-nums">{money(receipt.balance_cents)}</TableCell>
            <TableCell className="tabular-nums">
                <span className="block">
                    {text.tableLabels.warning}: {formatIsoDateBR(receipt.warning_on)}
                </span>
                <span>
                    {text.tableLabels.critical}: {formatIsoDateBR(receipt.critical_on)}
                </span>
            </TableCell>
            <TableCell>
                <Badge tone={badge.tone}>{badge.label}</Badge>
            </TableCell>
        </TableRow>
    );
}

/** Every third-party receipt with its pass-on deadline status. */
export function ReceiptsSection({ receipts }: { receipts: Receipt[] }) {
    const columns = [
        text.client,
        text.tableLabels.case,
        text.origin,
        text.tableLabels.creditDate,
        text.tableLabels.received,
        text.tableLabels.balance,
        text.tableLabels.passOnDeadline,
        text.tableLabels.status,
    ];
    return (
        <section aria-labelledby="receipts-heading" className="space-y-3">
            <SectionTitle id="receipts-heading" size="lg">
                {text.receiptList}
            </SectionTitle>
            <FinanceTable
                label={text.tableLabels.receiptList}
                caption={text.tableLabels.receiptCaption}
                minWidth={minWidth}
            >
                <HeadRow labels={columns} />
                <TableBody>
                    {receipts.map((receipt) => (
                        <ReceiptRow key={receipt.id} receipt={receipt} />
                    ))}
                </TableBody>
            </FinanceTable>
        </section>
    );
}

function StatementRow({ statement }: { statement: FundStatement }) {
    return (
        <TableRow>
            <th scope="row" className={rowHeaderClass}>
                <Link
                    className="ax-focus-ring rounded-control underline underline-offset-4"
                    href={`${path}/prestacoes/${statement.id}`}
                >
                    {statementNumber(statement)}
                </Link>
            </th>
            <TableCell>{statement.client_name}</TableCell>
            <TableCell className="tabular-nums">{formatIsoDateBR(statement.transferred_on)}</TableCell>
            <TableCell className="tabular-nums">{money(statement.gross_cents)}</TableCell>
            <TableCell className="tabular-nums">{money(statement.net_cents)}</TableCell>
            <TableCell>{statement.proof_reference}</TableCell>
        </TableRow>
    );
}

/** Statements already issued, linking to their detail page. */
export function StatementsSection({ statements }: { statements: FundStatement[] }) {
    const columns = [
        text.tableLabels.statementNumber,
        text.client,
        text.transferDate,
        text.gross,
        text.netPassedOn,
        text.tableLabels.document,
    ];
    return (
        <section aria-labelledby="statements-heading" className="space-y-3">
            <SectionTitle id="statements-heading" size="lg">
                {text.issuedStatements}
            </SectionTitle>
            <FinanceTable label={text.tableLabels.statements} minWidth={minWidth}>
                <HeadRow labels={columns} />
                <TableBody>
                    {statements.map((statement) => (
                        <StatementRow key={statement.id} statement={statement} />
                    ))}
                </TableBody>
            </FinanceTable>
        </section>
    );
}
