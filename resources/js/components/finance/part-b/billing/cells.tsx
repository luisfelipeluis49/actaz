import { Link } from '@inertiajs/react';

import { caseBillingText as text } from '../../../../i18n/caseBilling';
import { cn, TableCell } from '../../../ui';
import { isZero, money } from '../money';

const LINK = 'ax-focus-ring rounded-control underline decoration-border-strong underline-offset-4';

/** An amount in its column: a link to the screen that acts on it, or a quiet dash when there is none. */
export function Amount({ cents, href, label, strong }: AmountProps) {
    const empty = isZero(cents);
    return (
        <TableCell className={cn('text-right whitespace-nowrap tabular-nums', strong && 'font-semibold')}>
            {empty ? (
                <span className="font-normal text-foreground-muted">{text.nothing}</span>
            ) : href ? (
                <Link href={href} aria-label={label} className={`${LINK} hover:decoration-current`}>
                    {money(cents)}
                </Link>
            ) : (
                money(cents)
            )}
        </TableCell>
    );
}

export type AmountProps = { cents: string; href?: string; label?: string; strong?: boolean };
