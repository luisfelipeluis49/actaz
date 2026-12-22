import { cn } from '../../../ui';
import type { FlowItem } from './flow';

/** How each series is drawn, here and in the chart. What is expected is lighter, with an outline. */
export const SOLID = { in: 'bg-primary', out: 'bg-border-strong' };
export const EXPECTED = { in: 'border-primary bg-primary/15', out: 'border-border-strong bg-border-strong/15' };
export const LINE = 'bg-accent dark:bg-foreground';

/** The mark of a series beside its name. */
export function Swatch({ kind, expected }: Pick<FlowItem, 'kind' | 'expected'>) {
    if (kind === 'balance') return <span aria-hidden="true" className={cn('h-0.5 w-3 rounded-pill', LINE)} />;
    if (kind === 'personal') return <span aria-hidden="true" className="w-3" />;
    const look = expected ? cn('border-[1.5px]', EXPECTED[kind]) : SOLID[kind];
    return <span aria-hidden="true" className={cn('size-3 shrink-0 rounded-[0.1875rem]', look)} />;
}
