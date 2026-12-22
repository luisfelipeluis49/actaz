import { FilterBar, FilterGroup, type Filters, FilterSelect, type SelectOption, Stat, useFilters } from '../../../ui';
import { addMonths, monthName, shortDate, today } from '../dates';
import { Figure, longest } from '../Figure';
import { activeAccounts } from '../ledger-types';
import { isZero, money } from '../money';
import {
    lineCount,
    type Months,
    periodText,
    RECONCILIATION_URL,
    type ReconciliationPage,
    type Summary,
    totalOf,
} from './lines';

/** "8 linhas esperam conciliação em dezembro". */
export function reconciliationSummary({ summary, filters }: ReconciliationPage): string {
    if (!summary) return 'Nenhuma conta cadastrada';
    const period = periodText(filters, today());
    if (totalOf(summary) === 0) return `Nenhum extrato importado em ${period}`;
    const { pending_count: pending } = summary;
    if (pending === 0) return `Tudo conciliado em ${period}`;
    return `${lineCount(pending)} ${pending === 1 ? 'espera' : 'esperam'} conciliação em ${period}`;
}

/** How far back the list of months goes. */
const MONTHS = 24;

/** The latest months, and those in the address when they are older. */
function monthOptions({ from, until }: Months, now: string): string[] {
    const latest = Array.from({ length: MONTHS }, (_, index) => addMonths(now, -index));
    return [...new Set([...latest, from, until])].sort().toReversed();
}

export function useReconciliationFilters({ accounts, selected_account_id: account, filters }: ReconciliationPage) {
    const month = today().slice(0, 7);
    /* The server starts with the first active account too. */
    const usual = String(activeAccounts(accounts)[0]?.id ?? '');
    const defaults = { account_id: usual, from: month, until: month };
    return useFilters(RECONCILIATION_URL, { account_id: account, ...filters }, { defaults });
}

const capital = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);

export function ReconciliationFilterBar({
    filters,
    accounts,
}: {
    filters: Filters;
    accounts: ReconciliationPage['accounts'];
}) {
    const { from, until } = filters.values;
    const months = monthOptions({ from, until }, today());
    const options = (outside: (month: string) => boolean): SelectOption[] =>
        months.map((month) => ({ value: month, label: capital(monthName(month)), disabled: outside(month) }));
    return (
        <FilterBar label="Filtrar conciliação" filters={filters}>
            <FilterGroup>
                <FilterSelect
                    name="account_id"
                    label="Conta"
                    options={accounts.map(({ id, name, active }) => ({
                        value: String(id),
                        label: active ? name : `${name} (inativa)`,
                    }))}
                />
                <FilterSelect name="from" label="De" options={options((month) => month > until)} />
                <FilterSelect name="until" label="até" options={options((month) => month < from)} />
            </FilterGroup>
        </FilterBar>
    );
}

/** Lines dealt with, out of all in the statement. The bar grows with each one. */
function Progress({ summary }: { summary: Summary }) {
    const { reconciled_count: reconciled, ignored_count: ignored } = summary;
    const total = totalOf(summary);
    const parts = [
        { key: 'reconciled', count: reconciled, look: 'bg-accent' },
        { key: 'ignored', count: ignored, look: 'bg-border-strong' },
    ];
    return (
        <span aria-hidden="true" className="flex h-1.5 overflow-hidden rounded-pill bg-foreground/8">
            {parts.map(({ key, count, look }) => (
                <span
                    key={key}
                    className={`${look} transition-[width] duration-(--ax-duration-move) ease-(--ax-ease-move)`}
                    style={{ width: `${(count / total) * 100}%` }}
                />
            ))}
        </span>
    );
}

/** `room`: characters of the longest amount, so that the numbers of all tiles have one size. */
type TileProps = { summary: Summary; room: number };

function ProgressTile({ summary, room }: TileProps) {
    const { reconciled_count: reconciled, pending_count: pending, ignored_count: ignored } = summary;
    const rest = [
        pending === 1 ? '1 pendente' : `${pending} pendentes`,
        ignored > 0 && (ignored === 1 ? '1 ignorada' : `${ignored} ignoradas`),
    ].filter(Boolean);
    return (
        <Stat
            className="@container"
            label="Linhas conciliadas"
            value={
                <span aria-live="polite">
                    <Figure room={room}>{`${reconciled} de ${totalOf(summary)}`}</Figure>
                </span>
            }
            hint={rest.join(', ')}
        >
            <Progress summary={summary} />
        </Stat>
    );
}

/** What the bank says beside what the books say, on the date of the statement's balance. */
function Balances({ summary, room }: TileProps) {
    const { statement_balance_cents: bank, statement_balance_date: date } = summary;
    const [books, difference] = [summary.statement_ledger_balance_cents ?? '0', summary.difference_cents ?? '0'];
    const equal = isZero(difference);
    const amount = (cents: string) => <Figure room={room}>{money(cents)}</Figure>;
    return (
        <>
            <Stat
                className="@container"
                label="Saldo do extrato"
                value={amount(bank!)}
                hint={date && `Em ${shortDate(date)}`}
            />
            <Stat className="@container" label="Saldo no sistema" value={amount(books)} hint="Na mesma data" />
            <Stat
                className="@container"
                label="Diferença"
                value={amount(difference)}
                tone={equal ? 'success' : 'danger'}
                hint={equal ? 'Os saldos batem' : 'Extrato menos sistema'}
            />
        </>
    );
}

const entryCount = (count: number) => (count === 1 ? '1 lançamento' : `${count} lançamentos`);

type TilesProps = { summary: Summary; filters: Months };

export function ReconciliationTiles({ summary, filters }: TilesProps) {
    const { statement_balance_cents: bank, ledger_balance_cents: books, unmatched_entry_count: loose } = summary;
    const amounts = bank === null ? [books] : [bank, summary.statement_ledger_balance_cents, summary.difference_cents];
    const room = longest(amounts.map((cents) => money(cents ?? '0')));
    const end = `No fim de ${monthName(filters.until, today())}`;
    return (
        <section
            aria-label="Resumo do período"
            className="grid gap-4 sm:grid-cols-2 lg:grid-flow-col lg:auto-cols-fr lg:grid-cols-none"
        >
            {totalOf(summary) > 0 && <ProgressTile summary={summary} room={room} />}
            {bank === null ? (
                <>
                    <Stat
                        className="@container"
                        label="Saldo no sistema"
                        value={<Figure>{money(books)}</Figure>}
                        hint={end}
                    />
                    <Stat label="Lançamentos sem extrato" value={String(loose)} hint="No período" />
                </>
            ) : (
                <Balances summary={summary} room={room} />
            )}
        </section>
    );
}

/** Two facts that the balances leave out: what the books have alone, and where they end the period. */
export function BooksNote({ summary, filters }: TilesProps) {
    const { statement_balance_cents: bank, ledger_balance_cents: books, unmatched_entry_count: loose } = summary;
    if (bank === null) return null;
    const alone =
        loose === 0 ? 'Todos os lançamentos estão no extrato.' : `${entryCount(loose)} do período fora do extrato.`;
    return (
        <p className="text-xs text-foreground-muted">
            {alone} Saldo no sistema no fim de {monthName(filters.until, today())}: {money(books)}.
        </p>
    );
}
