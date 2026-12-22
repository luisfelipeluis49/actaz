import { cn, Stat } from '../../../ui';
import { Figure, longest } from '../Figure';
import { isZero, money, sumCents } from '../money';
import { type AgingPage, RANGES } from './clients';

const titleCount = (count: number) => (count === 1 ? '1 título' : `${count} títulos`);

/** From this size up to the full one of the tile, as the amount nears the largest. */
const SMALLEST = 0.62;

type Range = { key: string; label: string; look: string; cents: string; count: number };

type TileProps = { range: Range; largest: number; room: number };

function Tile({ range, largest, room }: TileProps) {
    const nothing = isZero(range.cents);
    const size = nothing ? SMALLEST : SMALLEST + (1 - SMALLEST) * (Number(range.cents) / largest);
    return (
        <Stat
            className="@container"
            label={
                <span className="flex items-center gap-2">
                    <span
                        aria-hidden="true"
                        className={cn('size-2.5 rounded-full', nothing ? 'bg-border-strong/40' : range.look)}
                    />
                    {range.label}
                </span>
            }
            value={
                <span className={cn(nothing && 'font-medium text-foreground-muted')}>
                    <Figure room={room} size={size}>
                        {money(range.cents)}
                    </Figure>
                </span>
            }
            hint={nothing ? 'Nada em atraso' : titleCount(range.count)}
        />
    );
}

/** The ranges side by side: how much of the debt is still recent, and how much is old. */
function Shares({ ranges }: { ranges: Range[] }) {
    return (
        <div aria-hidden="true" className="flex h-2.5 gap-0.5 overflow-hidden rounded-pill">
            {ranges
                .filter(({ cents }) => !isZero(cents))
                .map(({ key, cents, look }) => (
                    <span key={key} className={cn('min-w-1.5', look)} style={{ flexGrow: Number(cents) }} />
                ))}
        </div>
    );
}

/** The four ranges: the larger the amount, the larger its number. */
export function AgingTiles({ rows, totals }: AgingPage) {
    const ranges = RANGES.map((range) => ({
        ...range,
        cents: totals[range.key] ?? '0',
        count: rows.filter(({ bucket }) => bucket === range.key).length,
    }));
    const largest = Math.max(...ranges.map(({ cents }) => Number(cents)));
    const room = longest(ranges.map(({ cents }) => money(cents)));
    return (
        <section aria-label="Totais por tempo de atraso" className="space-y-4">
            <div className="grid grid-cols-2 gap-4 lg:grid-cols-4">
                {ranges.map((range) => (
                    <Tile key={range.key} range={range} largest={largest} room={room} />
                ))}
            </div>
            <Shares ranges={ranges} />
        </section>
    );
}

export const owedCents = ({ totals }: AgingPage) => sumCents(Object.values(totals));
