import { financeOverviewText as text } from '../../../../i18n/financeOverview';
import { Stat, type StatTone } from '../../../ui';
import { monthName } from '../dates';
import { Figure, longest } from '../Figure';
import { isZero, money } from '../money';
import type { Balance, OverviewPage } from './types';

type Tile = { label: string; cents: string; hint: string; href: string; tone?: StatTone };

function titlesTile(label: string, kind: string, balance: Balance): Tile {
    const late = !isZero(balance.overdue_cents);
    return {
        label,
        cents: balance.open_cents,
        hint: late ? text.overdueHint(money(balance.overdue_cents)) : text.nothingOverdue,
        href: `/erp/financeiro/titulos?kind=${kind}`,
    };
}

function tilesOf({ cash, receivable, payable, month, today }: OverviewPage): Tile[] {
    const books = `/erp/financeiro/livros-e-relatorios?from=${month.month}&until=${month.month}`;
    return [
        {
            label: text.cash,
            cents: cash.today_cents,
            hint: text.cashHint,
            href: '/erp/financeiro/fluxo-de-caixa',
            tone: cash.today_cents.startsWith('-') ? 'danger' : 'neutral',
        },
        titlesTile(text.receivable, 'receber', receivable),
        titlesTile(text.payable, 'pagar', payable),
        {
            label: text.result(monthName(month.month, today)),
            cents: month.result_cents,
            hint: text.resultHint(month.recognition, money(month.income_cents), money(month.expense_cents)),
            href: books,
            tone: month.result_cents.startsWith('-') ? 'danger' : 'neutral',
        },
    ];
}

/** How the office is doing: four numbers, each the one of the screen it opens. */
export function Figures(page: OverviewPage) {
    const tiles = tilesOf(page);
    const room = longest(tiles.map(({ cents }) => money(cents)));
    return (
        <section aria-label={text.figures} className="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
            {tiles.map(({ label, cents, hint, href, tone }) => (
                <Stat
                    key={label}
                    className="@container"
                    label={label}
                    value={<Figure room={room}>{money(cents)}</Figure>}
                    hint={hint}
                    href={href}
                    tone={tone}
                />
            ))}
        </section>
    );
}
