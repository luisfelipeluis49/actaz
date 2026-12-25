import { addDays, addMonths, monthName, shortDate, weekday } from '../dates';
import { sumCents } from '../money';

export type Grouping = 'day' | 'week' | 'month';
export type FlowRow = {
    period: string;
    bucket: string;
    realized_in_cents: string;
    realized_out_cents: string;
    projected_in_cents: string;
    projected_out_cents: string;
    personal_expense_cents: string;
    running_balance_cents: string;
};
export type FlowFilters = { from: string; until: string; grouping: Grouping; account_id: number | null };
/** What the server sends to the page of the cash flow. */
export type FlowPage = {
    firm: { name: string };
    rows: FlowRow[];
    accounts: { id: number; name: string; active: boolean }[];
    /** A period in which nothing moves has no row that tells it. */
    starting_balance_cents?: string;
    filters: FlowFilters;
};

/** Money that came or went, and money that is expected to. */
export type Amounts = {
    realizedIn: string;
    realizedOut: string;
    projectedIn: string;
    projectedOut: string;
    personal: string;
};
export type Period = Amounts & {
    /** As the server names it: the day, the Monday of the week, or the month. */
    key: string;
    start: string;
    end: string;
    /** What the accounts hold at its end. Not known for a period that is over. */
    balance: string | null;
    /** The server only names the periods in which something moves. */
    moves: boolean;
};
export type Flow = {
    periods: Period[];
    /** The period today is in; -1 when it is out of the range. */
    current: number;
    /** What the accounts hold now, or are expected to hold when the range starts after today. */
    startingBalance: string | null;
    startsLater: boolean;
    /** Late titles: no day of the calendar has them, but the expected balance counts them. */
    overdue: (Amounts & { balance: string }) | null;
};

const OVERDUE = 'Vencidos';

/** The name the server gives to the period of a date. */
export function keyOf(date: string, grouping: Grouping): string {
    if (grouping === 'month') return date.slice(0, 7);
    return grouping === 'week' ? addDays(date, -weekday(date)) : date;
}

const nextKey = (key: string, grouping: Grouping) =>
    grouping === 'month' ? addMonths(key, 1) : addDays(key, grouping === 'week' ? 7 : 1);

function spanOf(key: string, grouping: Grouping) {
    if (grouping !== 'month') return { start: key, end: grouping === 'week' ? addDays(key, 6) : key };
    return { start: `${key}-01`, end: addDays(`${addMonths(key, 1)}-01`, -1) };
}

function amountsOf(rows: FlowRow[]): Amounts {
    const sum = (field: keyof FlowRow) => sumCents(rows.map((row) => row[field]));
    return {
        realizedIn: sum('realized_in_cents'),
        realizedOut: sum('realized_out_cents'),
        projectedIn: sum('projected_in_cents'),
        projectedOut: sum('projected_out_cents'),
        personal: sum('personal_expense_cents'),
    };
}

/** The server adds each row to the balance it starts from, so the first one tells where it started. */
function balanceBefore([first]: FlowRow[]): string | null {
    if (!first) return null;
    const { running_balance_cents: after, projected_in_cents: income, projected_out_cents: expense } = first;
    return (BigInt(after) - BigInt(income) + BigInt(expense)).toString();
}

function group(rows: FlowRow[]) {
    const groups = new Map<string, FlowRow[]>();
    for (const row of rows) groups.set(row.period, [...(groups.get(row.period) ?? []), row]);
    return groups;
}

/**
 * Every period of the range, moved or not, so a chart keeps the distances of the calendar. From today
 * on each one has the balance expected at its end; before today the server has no such balance.
 */
type FlowSource = Pick<FlowPage, 'rows' | 'filters' | 'starting_balance_cents'>;

export function flowOf({ rows, filters, starting_balance_cents: given }: FlowSource, now: string): Flow {
    const { from, until, grouping } = filters;
    const groups = group(rows);
    const late = groups.get(OVERDUE);
    const startsLater = from > now;
    const startingBalance = balanceBefore(rows) ?? (startsLater ? (given ?? null) : null);
    const [currentKey, lastKey] = [keyOf(now, grouping), keyOf(until, grouping)];
    let balance = late?.at(-1)?.running_balance_cents ?? startingBalance;
    const periods: Period[] = [];
    for (let key = keyOf(from, grouping); key <= lastKey; key = nextKey(key, grouping)) {
        const own = groups.get(key) ?? [];
        const over = key < currentKey;
        if (!over) balance = own.at(-1)?.running_balance_cents ?? balance;
        periods.push({
            key,
            ...spanOf(key, grouping),
            ...amountsOf(own),
            balance: over ? null : balance,
            moves: own.length > 0,
        });
    }
    return {
        periods,
        current: periods.findIndex(({ key }) => key === currentKey),
        startingBalance,
        startsLater,
        overdue: late ? { ...amountsOf(late), balance: late[late.length - 1].running_balance_cents } : null,
    };
}

/** The first period with the smallest expected balance. */
export function lowestOf({ periods }: Flow): Period | null {
    const known = periods.filter(({ balance }) => balance !== null);
    return known.reduce<Period | null>(
        (low, period) => (low === null || BigInt(period.balance!) < BigInt(low.balance!) ? period : low),
        null,
    );
}

/** "22/12/2026", "21 a 27/12/2026" or "dezembro de 2026". */
export function periodName({ start, end }: Pick<Period, 'start' | 'end'>, grouping: Grouping): string {
    if (grouping === 'month') return monthName(start);
    if (grouping === 'day') return shortDate(start);
    const sameMonth = start.slice(0, 7) === end.slice(0, 7);
    return `${sameMonth ? start.slice(8) : shortDate(start, end)} a ${shortDate(end)}`;
}

/** One line of the table: what a period brought, or what it is expected to bring. */
export type FlowLine = {
    key: string;
    name: string;
    income: string;
    expense: string;
    personal: string;
    balance: string | null;
};

/** What happened, and what is expected with the balance it leads to. Late titles come first. */
export function linesOf({ rows, filters: { grouping } }: Pick<FlowPage, 'rows' | 'filters'>) {
    const isExpected = ({ bucket }: FlowRow) => bucket === OVERDUE || bucket === 'Projetado';
    const line = (key: string, own: FlowRow[], expected: boolean): FlowLine => {
        const amounts = amountsOf(own);
        return {
            key,
            name: key === OVERDUE ? OVERDUE : periodName(spanOf(key, grouping), grouping),
            income: expected ? amounts.projectedIn : amounts.realizedIn,
            expense: expected ? amounts.projectedOut : amounts.realizedOut,
            personal: amounts.personal,
            balance: expected ? own[own.length - 1].running_balance_cents : null,
        };
    };
    const lines = (expected: boolean) =>
        [...group(rows.filter((row) => isExpected(row) === expected))].map(([key, own]) => line(key, own, expected));
    return { done: lines(false), expected: lines(true) };
}

export type FlowItem = { kind: 'in' | 'out' | 'balance' | 'personal'; expected: boolean; label: string; cents: string };

/** What there is to say about a period: only what moved, and the balance when it is known. */
export function itemsOf(period: Period): FlowItem[] {
    const items: FlowItem[] = [
        { kind: 'in', expected: false, label: 'Entradas', cents: period.realizedIn },
        { kind: 'in', expected: true, label: 'Entradas previstas', cents: period.projectedIn },
        { kind: 'out', expected: false, label: 'Saídas', cents: period.realizedOut },
        { kind: 'out', expected: true, label: 'Saídas previstas', cents: period.projectedOut },
        { kind: 'personal', expected: false, label: 'Despesa pessoal', cents: period.personal },
    ];
    const moved = items.filter(({ cents }) => BigInt(cents) !== 0n);
    if (period.balance === null) return moved;
    return [...moved, { kind: 'balance', expected: true, label: 'Saldo no fim', cents: period.balance }];
}
