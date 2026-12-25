import { Link, router, usePage } from '@inertiajs/react';
import { useState } from 'react';

import { FilterBar, FilterDate, FilterGroup, FilterSelect, Notice, Segmented, useFilters } from '../../../ui';
import { addDays, addMonths, shortDate } from '../dates';
import { usePeriod, within } from '../forms/usePeriod';
import { optionsOf } from '../ledger-types';
import { isZero, money } from '../money';
import { type Flow, type FlowFilters, type FlowPage, type Grouping, lowestOf, periodName } from './flow';

export const CASH_FLOW_URL = '/erp/financeiro/fluxo-de-caixa';
const TITLES_URL = '/erp/financeiro/titulos';

/** "R$ 89.337,00 em caixa hoje, R$ 189.382,00 previstos para 22/03/2027". */
export function flowSummary(flow: Flow, { accounts, filters }: FlowPage, now: string): string {
    const { startingBalance, startsLater, periods } = flow;
    if (startingBalance === null) return 'Sem movimentos no período';
    const account = accounts.find(({ id }) => id === filters.account_id);
    const place = account ? `em ${account.name}` : 'em caixa';
    const day = startsLater ? `previstos ${place} no início de ${shortDate(filters.from)}` : `${place} hoje`;
    const held = `${money(startingBalance)} ${day}`;
    const last = periods[periods.length - 1]?.balance;
    return last && filters.until > now ? `${held}, ${money(last)} previstos para ${shortDate(filters.until)}` : held;
}

const REFUSAL = 'Use até 12 meses antes e depois de hoje.';

/** The same day twelve months away, or the last one before it that exists: the server's limits. */
function yearAway(date: string, months: number): string {
    const month = addMonths(date, months);
    const day = `${month}-${date.slice(8)}`;
    const last = addDays(`${addMonths(month, 1)}-01`, -1);
    return day < last ? day : last;
}

/** Period and account are filters; the size of a period is how they are shown, so "Limpar" keeps it. */
export function useFlowFilters({ from, until, grouping, account_id }: FlowFilters, now: string) {
    const [size, setSize] = useState(grouping);
    const defaults = { from: addDays(now, -30), until: addDays(now, 90) };
    const kept = useFilters(CASH_FLOW_URL, { from, until, account_id }, { defaults, fixed: { grouping: size } });
    const limits = { min: yearAway(now, -12), max: yearAway(now, 12) };
    const { filters, problem } = usePeriod(kept, within({ ...limits, refusal: REFUSAL }));
    const resize = (next: Grouping) => {
        setSize(next);
        const chosen = Object.entries(kept.values).filter(([name]) => kept.isActive(name));
        const query = { ...Object.fromEntries(chosen), grouping: next };
        router.get(CASH_FLOW_URL, query, { preserveState: true, preserveScroll: true, replace: true });
    };
    return { filters, problem, limits, size, resize };
}

const SIZES: { value: Grouping; label: string }[] = [
    { value: 'day', label: 'Dia' },
    { value: 'week', label: 'Semana' },
    { value: 'month', label: 'Mês' },
];

type BarProps = ReturnType<typeof useFlowFilters> & { accounts: FlowPage['accounts'] };

export function FlowFilterBar({ accounts, filters, problem, limits, size, resize }: BarProps) {
    const { errors } = usePage<{ errors?: { from?: string; until?: string } }>().props;
    return (
        <FilterBar
            label="Filtrar fluxo de caixa"
            filters={filters}
            summary={problem ?? errors?.from ?? errors?.until}
            end={<Segmented label="Tamanho do período" value={size} options={SIZES} onChange={resize} />}
        >
            <FilterGroup>
                <FilterDate name="from" label="De" min={limits.min} max={filters.values.until || limits.max} />
                <FilterDate name="until" label="até" min={filters.values.from || limits.min} max={limits.max} />
                <FilterSelect name="account_id" label="Conta" empty="Todas" options={optionsOf(accounts)} />
            </FilterGroup>
        </FilterBar>
    );
}

const LINK = 'ax-focus-ring rounded-control underline underline-offset-4';

/** The period starts after today, so even its first balance is only expected. */
export function StartsLater({ flow, from }: { flow: Flow; from: string }) {
    if (!flow.startsLater || flow.startingBalance === null) return null;
    return (
        <Notice tone="info" role="status">
            O saldo no início de {shortDate(from)} é uma previsão: o que há em caixa hoje, mais o que deve entrar e
            menos o que deve sair até lá. Títulos já vencidos não entram.
        </Notice>
    );
}

/** When the money is expected to run out. */
export function LowBalance({ flow, grouping }: { flow: Flow; grouping: Grouping }) {
    const lowest = lowestOf(flow);
    if (!lowest?.balance?.startsWith('-')) return null;
    const first = flow.periods.find(({ balance }) => balance?.startsWith('-'))!;
    return (
        <Notice
            tone="danger"
            role="status"
            title={`O dinheiro previsto acaba em ${periodName(first, grouping)}`}
            action={
                <Link href={`${TITLES_URL}?kind=pagar`} className={`${LINK} font-semibold`}>
                    Ver contas a pagar
                </Link>
            }
        >
            O saldo chega a {money(lowest.balance)} em {periodName(lowest, grouping)}.
        </Notice>
    );
}

/** The expected balance takes late titles for paid, and the chart has no day for them. */
export function LateTitles({ overdue }: Pick<Flow, 'overdue'>) {
    if (!overdue) return null;
    const late = [
        { kind: 'receber', cents: overdue.projectedIn },
        { kind: 'pagar', cents: overdue.projectedOut },
    ].filter(({ cents }) => !isZero(cents));
    return (
        <p className="mt-3 text-xs text-foreground-muted">
            O saldo previsto já conta os vencidos:{' '}
            {late.map(({ kind, cents }, index) => (
                <span key={kind}>
                    {index > 0 && ' e '}
                    <Link href={`${TITLES_URL}?kind=${kind}&overdue=true`} className={`${LINK} hover:text-foreground`}>
                        {money(cents)} a {kind}
                    </Link>
                </span>
            ))}
            .
        </p>
    );
}

/** Asks for the same period, account and size as a file. */
export function csvAddress({ from, until, grouping, account_id: account }: FlowFilters): string {
    const query = new URLSearchParams({ from, until, grouping });
    if (account !== null) query.set('account_id', String(account));
    return `${CASH_FLOW_URL}.csv?${query}`;
}
