import { Pop } from '../../../motion';
import { money } from '../money';
import { type Grouping, itemsOf, type Period, periodName } from './flow';
import type { Frame } from './frame';
import { Swatch } from './Swatch';

const WIDTH = 264;
const AWAY = 12;

/** "21 a 27/12/2026: Saídas R$ 64,00, Saldo no fim R$ 96.567,00", for those who listen. */
export function spoken(period: Period, grouping: Grouping): string {
    const items = itemsOf(period).map(({ label, cents }) => `${label} ${money(cents)}`);
    return `${periodName(period, grouping)}: ${items.join(', ') || 'sem movimento'}`;
}

type TooltipProps = { period: Period; index: number; grouping: Grouping; frame: Frame };

/** The numbers of the period under the pointer or the keyboard, on the side with more room. */
export function FlowTooltip({ period, index, grouping, frame }: TooltipProps) {
    const [left, right] = [frame.x(index), frame.x(index + 1)];
    const x = right + AWAY + WIDTH > frame.width ? left - AWAY - WIDTH : right + AWAY;
    const items = itemsOf(period);
    return (
        <div
            aria-hidden="true"
            className="pointer-events-none absolute top-8 left-0 transition-transform duration-(--ax-duration-move) ease-(--ax-ease-move)"
            style={{ transform: `translateX(${Math.max(0, x)}px)`, width: WIDTH }}
        >
            <Pop className="w-full">
                <div className="w-full rounded-card border border-border bg-surface-elevated px-3.5 py-3 text-xs shadow-elev-2">
                    <p className="font-medium text-foreground-muted">{periodName(period, grouping)}</p>
                    {items.length === 0 && <p className="mt-1.5 text-sm">Sem movimento</p>}
                    <ul className="mt-1.5 grid gap-1">
                        {items.map((item) => (
                            <li key={item.label} className="flex items-center gap-2">
                                <Swatch {...item} />
                                <span className="flex-1 whitespace-nowrap text-foreground-muted">{item.label}</span>
                                <strong className="text-sm font-semibold tabular-nums">{money(item.cents)}</strong>
                            </li>
                        ))}
                    </ul>
                </div>
            </Pop>
        </div>
    );
}
