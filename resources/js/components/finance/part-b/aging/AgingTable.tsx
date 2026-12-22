import { Link } from '@inertiajs/react';
import { Fragment, useMemo, useState } from 'react';

import {
    Avatar,
    buttonClasses,
    cn,
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeaderCell,
    TableRow,
} from '../../../ui';
import { LockIcon } from '../../../ui/RecordResults';
import { CaseReference } from '../CaseReference';
import { shortDate } from '../dates';
import { PersonIcon } from '../icons';
import { money } from '../money';
import { FLEXIBLE, NameCell } from '../NameCell';
import { clientsOf, daysText, inOrder, isHidden, type LateClient, type LateTitle, type Order, RANGES } from './clients';

const titlesOf = (contact: number) => `/erp/financeiro/titulos?kind=receber&overdue=true&contact_id=${contact}`;

function Days({ title }: { title: LateTitle }) {
    const range = RANGES.find(({ key }) => key === title.bucket);
    return (
        <span className="inline-flex items-center gap-2 whitespace-nowrap tabular-nums">
            <span aria-hidden="true" className={cn('size-2.5 rounded-full', range?.look)} />
            {daysText(title.overdue_days)}
        </span>
    );
}

const HIDDEN = 'Só a equipe do processo vê estes dados';

function About({ title }: { title: LateTitle }) {
    if (isHidden(title)) return HIDDEN;
    return (
        <>
            {title.description}
            {title.case_reference && ' · '}
            <CaseReference text={title.case_reference} />
        </>
    );
}

function Chevron({ up }: { up: boolean }) {
    return (
        <svg
            aria-hidden="true"
            viewBox="0 0 24 24"
            className={cn('size-3.5 transition-transform duration-200', up && 'rotate-180')}
            fill="none"
            stroke="currentColor"
            strokeWidth="2.2"
            strokeLinecap="round"
            strokeLinejoin="round"
        >
            <path d="m6 9 6 6 6-6" />
        </svg>
    );
}

/** The client's initials; a sign when the title has no client, or the case is not for this person. */
function Mark({ client }: { client: LateClient }) {
    if (client.contactId !== null) return <Avatar name={client.name} size="md" />;
    return (
        <span className="grid size-9 shrink-0 place-items-center rounded-full bg-surface-subtle text-foreground-muted">
            {isHidden(client.oldest) ? <LockIcon className="size-[1.125rem]" /> : <PersonIcon />}
        </span>
    );
}

type RowProps = { client: LateClient; opened: boolean; onToggle: () => void };

function Name({ client, opened, onToggle }: RowProps) {
    const { name, titles, oldest } = client;
    return (
        <NameCell>
            <div className="flex items-center gap-3">
                <Mark client={client} />
                <div className="min-w-0">
                    <p className="truncate font-medium" title={name}>
                        {name}
                    </p>
                    {titles.length === 1 ? (
                        <p className="mt-0.5 truncate text-xs text-foreground-muted" title={oldest.description}>
                            <About title={oldest} />
                        </p>
                    ) : (
                        <button
                            type="button"
                            aria-expanded={opened}
                            aria-label={`${titles.length} títulos de ${name}`}
                            onClick={onToggle}
                            className="ax-focus-ring mt-0.5 inline-flex cursor-pointer items-center gap-1 rounded-sm text-xs text-foreground-muted transition-colors hover:text-foreground"
                        >
                            {titles.length} títulos
                            <Chevron up={opened} />
                        </button>
                    )}
                </div>
            </div>
        </NameCell>
    );
}

function ClientRow(props: RowProps) {
    const { name, oldest, cents, contactId } = props.client;
    return (
        <TableRow>
            <Name {...props} />
            <TableCell>
                <p className="font-medium">
                    <Days title={oldest} />
                </p>
                <p className="mt-0.5 pl-[1.125rem] text-xs whitespace-nowrap text-foreground-muted tabular-nums">
                    desde {shortDate(oldest.due_on)}
                </p>
            </TableCell>
            <TableCell className="text-right font-medium whitespace-nowrap tabular-nums">{money(cents)}</TableCell>
            <TableCell className="py-2 text-right">
                {contactId !== null && (
                    <Link
                        href={titlesOf(contactId)}
                        aria-label={`Ver títulos vencidos de ${name}`}
                        className={buttonClasses('secondary', 'sm')}
                    >
                        Ver títulos
                    </Link>
                )}
            </TableCell>
        </TableRow>
    );
}

/** One of several titles of the client above it, under the same columns. */
function TitleRow({ title }: { title: LateTitle }) {
    return (
        <TableRow className="bg-surface-subtle text-foreground-muted">
            <th scope="row" className={cn('w-full py-2.5 pr-4 pl-16 text-left font-normal', FLEXIBLE)}>
                <p className="truncate" title={title.description}>
                    {isHidden(title) ? HIDDEN : title.description}
                </p>
                {!isHidden(title) && (
                    <p className="mt-0.5 truncate text-xs">
                        <CaseReference text={title.case_reference} />
                    </p>
                )}
            </th>
            <TableCell className="py-2.5">
                <Days title={title} />
                <p className="pl-[1.125rem] text-xs whitespace-nowrap tabular-nums">desde {shortDate(title.due_on)}</p>
            </TableCell>
            <TableCell className="py-2.5 text-right whitespace-nowrap tabular-nums">
                {money(title.outstanding_cents)}
            </TableCell>
            <TableCell />
        </TableRow>
    );
}

type HeadProps = { order: Order; onOrder: (order: Order) => void };

function Head({ order, onOrder }: HeadProps) {
    /* The first press shows the oldest or the largest first: those are the calls to make. */
    const sorting = (by: Order['by']) => ({
        sort: order.by === by ? order.direction : ('none' as const),
        onSort: () => {
            const turned = order.by === by && order.direction === 'descending';
            onOrder({ by, direction: turned ? 'ascending' : 'descending' });
        },
    });
    return (
        <TableHead>
            <tr>
                <TableHeaderCell>Cliente</TableHeaderCell>
                <TableHeaderCell {...sorting('days')}>Atraso</TableHeaderCell>
                <TableHeaderCell {...sorting('cents')} className="text-right">
                    Em aberto
                </TableHeaderCell>
                <TableHeaderCell>
                    <span className="sr-only">Ações</span>
                </TableHeaderCell>
            </tr>
        </TableHead>
    );
}

/** Who owes, the oldest debt first. A client with several late titles opens to show each one. */
export function AgingTable({ rows }: { rows: LateTitle[] }) {
    const [order, setOrder] = useState<Order>({ by: 'days', direction: 'descending' });
    const [opened, setOpened] = useState<string | null>(null);
    const clients = useMemo(() => inOrder(clientsOf(rows), order), [rows, order]);
    return (
        <Table caption="Clientes em atraso, com o tempo e o valor em aberto" captionHidden>
            <Head order={order} onOrder={setOrder} />
            <TableBody>
                {clients.map((client) => {
                    const isOpened = opened === client.key;
                    const toggle = () => setOpened(isOpened ? null : client.key);
                    return (
                        <Fragment key={client.key}>
                            <ClientRow client={client} opened={isOpened} onToggle={toggle} />
                            {isOpened &&
                                client.titles.map((title, index) => (
                                    <TitleRow key={title.title_id ?? `hidden ${index}`} title={title} />
                                ))}
                        </Fragment>
                    );
                })}
            </TableBody>
        </Table>
    );
}
