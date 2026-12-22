import type { ReactNode } from 'react';

import { cn } from './cn';

export type Fact = {
    label: string;
    /** `null`, `undefined` or an empty text: not known. */
    value: ReactNode;
    /** Long text that needs the full width. */
    wide?: boolean;
};

const isKnown = ({ value }: Fact) => value !== null && value !== undefined && value !== '' && value !== false;

const list = new Intl.ListFormat('pt-BR', { type: 'conjunction' });

/**
 * What is known about a record, as label and value pairs. What is not known goes in one quiet line at
 * the end instead of a column of dashes.
 */
export function Facts({
    items,
    columns = 2,
    missing = true,
    className,
}: {
    items: (Fact | false | null | undefined)[];
    columns?: 1 | 2 | 3 | 4;
    /** Whether to say which facts are not filled in. */
    missing?: boolean;
    className?: string;
}) {
    const facts = items.filter((item) => Boolean(item)) as Fact[];
    const unknown = facts.filter((fact) => !isKnown(fact)).map(({ label }) => label.toLocaleLowerCase('pt-BR'));
    const grid = { 1: '', 2: 'sm:grid-cols-2', 3: 'sm:grid-cols-2 xl:grid-cols-3', 4: 'sm:grid-cols-2 xl:grid-cols-4' };
    return (
        <div className={className}>
            <dl className={cn('grid gap-x-6 gap-y-4', grid[columns])}>
                {facts.filter(isKnown).map(({ label, value, wide }) => (
                    <div key={label} className={cn('min-w-0', wide && 'col-span-full')}>
                        <dt className="text-[0.8125rem] text-foreground-muted">{label}</dt>
                        <dd className="mt-0.5 text-sm text-foreground [overflow-wrap:anywhere]">{value}</dd>
                    </div>
                ))}
            </dl>
            {missing && unknown.length > 0 && (
                <p className="mt-4 text-xs text-foreground-muted">Não informado: {list.format(unknown)}.</p>
            )}
        </div>
    );
}
