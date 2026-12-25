import { Link, router } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { CLOSING_PAGE, closingText as text, monthName } from '../../../../i18n/month-closing';
import { Badge, Button, cn, FormField, Input, Section } from '../../../ui';
import type { MonthRow } from './types';

function MonthLink({ row, current }: { row: MonthRow; current: boolean }) {
    return (
        <li>
            <Link
                href={`${CLOSING_PAGE}?month=${row.month}`}
                aria-current={current ? 'page' : undefined}
                className={cn(
                    'ax-focus-ring flex items-center justify-between gap-3 rounded-control px-3 py-2 text-sm text-foreground hover:bg-surface-subtle',
                    current && 'bg-neutral-subtle font-semibold',
                )}
            >
                <span className="first-letter:uppercase">{monthName(row.month)}</span>
                <Badge tone={row.closed ? 'success' : 'neutral'}>{row.closed ? text.closed : text.open}</Badge>
            </Link>
        </li>
    );
}

function OtherMonth({ month }: { month: string }) {
    const [value, setValue] = useState(month);
    const submit = (event: FormEvent) => {
        event.preventDefault();
        if (value) router.get(CLOSING_PAGE, { month: value });
    };
    return (
        <form onSubmit={submit} className="mt-4 flex items-end gap-2 border-t border-border pt-4">
            <FormField label={text.otherMonth} className="min-w-0 flex-1">
                <Input type="month" value={value} onChange={(event) => setValue(event.target.value)} />
            </FormField>
            <Button type="submit" variant="secondary">
                {text.show}
            </Button>
        </form>
    );
}

export function Months({ months, month }: { months: MonthRow[]; month: string }) {
    return (
        <Section title={text.months}>
            <ul className="-mx-3 space-y-0.5">
                {months.map((row) => (
                    <MonthLink key={row.month} row={row} current={row.month === month} />
                ))}
            </ul>
            <OtherMonth key={month} month={month} />
        </Section>
    );
}
