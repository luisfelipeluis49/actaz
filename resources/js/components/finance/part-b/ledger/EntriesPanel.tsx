import { useMemo, useState } from 'react';

import { closingText } from '../../../../i18n/month-closing';
import {
    Badge,
    Button,
    cn,
    DateBlock,
    EmptyState,
    FilterBar,
    FilterGroup,
    type Filters,
    FilterSelect,
    Menu,
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeaderCell,
    TableRow,
} from '../../../ui';
import { CaseReference } from '../CaseReference';
import { monthName } from '../dates';
import { LedgerIcon } from '../icons';
import { money } from '../money';
import { ENTRY_LIMIT, type LedgerAccount, type LedgerCategory, type LedgerEntry, optionsOf } from '../ledger-types';
import { NameCell } from '../NameCell';

/** Rows drawn at first and added with each "Mostrar mais". */
const PAGE = 50;

type EntriesProps = {
    entries: LedgerEntry[];
    accounts: LedgerAccount[];
    categories: LedgerCategory[];
    filters: Filters;
    canManage: boolean;
    onReverse: (id: number) => void;
    onCreate?: () => void;
};

const capital = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);

function EntryFilters({
    entries,
    accounts,
    categories,
    filters,
    count,
}: Omit<EntriesProps, 'canManage' | 'onReverse'> & { count: number }) {
    const months = [...new Set(entries.map(({ occurred_on: day }) => day.slice(0, 7)))];
    const used = new Set(entries.map(({ category_id: id }) => id));
    const summary = `${count === 1 ? '1 lançamento' : `${count} lançamentos`}${entries.length === ENTRY_LIMIT ? ' entre os 500 mais recentes' : ''}`;
    return (
        <FilterBar label="Filtrar lançamentos" filters={filters} summary={summary}>
            <FilterGroup>
                <FilterSelect name="account" label="Conta" empty="Todas" options={optionsOf(accounts)} />
                <FilterSelect
                    name="category"
                    label="Categoria"
                    empty="Todas"
                    options={optionsOf(categories.filter(({ id }) => used.has(id)))}
                />
                <FilterSelect
                    name="month"
                    label="Mês"
                    empty="Todos"
                    options={months.map((month) => ({ value: month, label: capital(monthName(month)) }))}
                />
            </FilterGroup>
        </FilterBar>
    );
}

type RowProps = { entry: LedgerEntry; reversed: boolean; canManage: boolean; onReverse: (id: number) => void };

function Name({ entry, reversed }: { entry: LedgerEntry; reversed: boolean }) {
    return (
        <NameCell>
            <p className="flex items-center gap-2">
                <span className="truncate font-medium" title={entry.description}>
                    {entry.description}
                </span>
                {reversed && <Badge>Estornado</Badge>}
                {entry.reverses_entry_id !== null && <Badge>Estorno</Badge>}
                {entry.corrects_month && <Badge>{closingText.correctsNote(entry.corrects_month)}</Badge>}
            </p>
            <p className="mt-0.5 truncate text-xs text-foreground-muted">
                {entry.category_name}
                {entry.case_reference && ' · '}
                <CaseReference text={entry.case_reference} />
                {entry.reversal_reason && ` · Motivo: ${entry.reversal_reason}`}
            </p>
        </NameCell>
    );
}

function Amount({ entry, reversed }: { entry: LedgerEntry; reversed: boolean }) {
    const income = entry.direction === 'entrada';
    return (
        <TableCell
            className={cn(
                'text-right font-medium whitespace-nowrap tabular-nums',
                income && 'text-success-emphasis',
                reversed && 'text-foreground-muted line-through decoration-1',
            )}
        >
            <span className="sr-only">{income ? 'Entrada de ' : 'Saída de '}</span>
            <span aria-hidden="true">{income ? '+' : '−'} </span>
            {money(entry.amount_cents)}
        </TableCell>
    );
}

function EntryRow({ entry, reversed, canManage, onReverse }: RowProps) {
    const done = reversed || entry.reverses_entry_id !== null;
    const settled = entry.active_title_settlement_id !== null;
    const kind = entry.direction === 'entrada' ? 'receber' : 'pagar';
    return (
        <TableRow>
            <TableCell className="pr-0">
                <DateBlock date={entry.occurred_on} />
            </TableCell>
            <Name entry={entry} reversed={reversed} />
            <TableCell className="whitespace-nowrap text-foreground-muted">{entry.account_name}</TableCell>
            <Amount entry={entry} reversed={reversed} />
            <TableCell className="py-2 text-right">
                <Menu
                    label={`Ações de ${entry.description}`}
                    items={[
                        /* A payment of a title is undone there, so the title opens again with it. */
                        canManage &&
                            settled && {
                                label: 'Estornar baixa no título',
                                href: `/erp/financeiro/titulos?kind=${kind}`,
                            },
                        canManage && !settled && !done && { label: 'Estornar', onSelect: () => onReverse(entry.id) },
                    ]}
                />
            </TableCell>
        </TableRow>
    );
}

function matches(entry: LedgerEntry, { account, category, month }: Filters['values']): boolean {
    return (
        (!account || String(entry.account_id) === account) &&
        (!category || String(entry.category_id) === category) &&
        entry.occurred_on.startsWith(month)
    );
}

function NoEntries({ filters, onCreate }: Pick<EntriesProps, 'filters' | 'onCreate'>) {
    if (filters.active) {
        return (
            <EmptyState
                icon={<LedgerIcon />}
                title="Nenhum lançamento com estes filtros"
                action={
                    <Button variant="secondary" onClick={filters.clear}>
                        Limpar filtros
                    </Button>
                }
            />
        );
    }
    return (
        <EmptyState
            icon={<LedgerIcon />}
            title="Nenhum lançamento"
            action={onCreate && <Button onClick={onCreate}>Novo lançamento</Button>}
        >
            Registre o que entra e sai das contas do escritório.
        </EmptyState>
    );
}

const HEADERS = [
    ['Data', 'pr-0'],
    ['Lançamento', ''],
    ['Conta', ''],
    ['Valor', 'text-right'],
];

type TableProps = Pick<EntriesProps, 'entries' | 'canManage' | 'onReverse'> & { reversed: Set<number | null> };

function EntriesTable({ entries, reversed, ...actions }: TableProps) {
    return (
        <Table caption="Lançamentos: data, descrição, conta e valor em reais" captionHidden>
            <TableHead>
                <tr>
                    {HEADERS.map(([label, look]) => (
                        <TableHeaderCell key={label} className={look}>
                            {label}
                        </TableHeaderCell>
                    ))}
                    <TableHeaderCell>
                        <span className="sr-only">Ações</span>
                    </TableHeaderCell>
                </tr>
            </TableHead>
            <TableBody>
                {entries.map((entry) => (
                    <EntryRow key={entry.id} entry={entry} reversed={reversed.has(entry.id)} {...actions} />
                ))}
            </TableBody>
        </Table>
    );
}

export function EntriesPanel(props: EntriesProps) {
    const { entries, filters, canManage, onReverse } = props;
    const [shown, setShown] = useState(PAGE);
    const found = useMemo(() => entries.filter((entry) => matches(entry, filters.values)), [entries, filters.values]);
    const reversed = useMemo(() => new Set(entries.map(({ reverses_entry_id: id }) => id)), [entries]);
    const visible = found.slice(0, shown);
    return (
        <div className="space-y-4">
            <EntryFilters {...props} count={found.length} />
            {found.length === 0 && <NoEntries {...props} />}
            {found.length > 0 && <EntriesTable entries={visible} {...{ reversed, canManage, onReverse }} />}
            {found.length > shown && (
                <div className="text-center">
                    <Button variant="secondary" onClick={() => setShown(shown + PAGE)}>
                        Mostrar mais {Math.min(PAGE, found.length - shown)}
                    </Button>
                </div>
            )}
        </div>
    );
}
