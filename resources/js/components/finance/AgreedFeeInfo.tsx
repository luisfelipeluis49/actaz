import { usePage } from '@inertiajs/react';

import { formatFinanceCents } from '../../i18n/finance-money';
import { nfseTaxText } from '../../i18n/nfse-tax';
import { Popover } from '../ui';
import { InfoIcon } from '../ui/icons';

const text = nfseTaxText.agreedFee;

/** An example worked out on the server, or `null` when the firm's answers do not decide the taxes. */
export type FeeTaxNotice = { fee_cents: string; tax_cents: string };

/**
 * Warns that CBS and IBS are inside the fee that is typed beside it. It goes in the `aside` of a <FormField>, and
 * the page sends `fee_tax_notice` for an example with the firm's own rates. `general` leaves the example out, where
 * the fee is a percentage or depends on a result.
 */
export function AgreedFeeInfo({ general = false }: { general?: boolean }) {
    const { fee_tax_notice } = usePage<{ fee_tax_notice?: FeeTaxNotice | null }>().props;
    const notice = general ? null : fee_tax_notice;
    const trigger = (
        <button
            type="button"
            aria-label={text.label}
            className="ax-focus-ring -my-1.5 flex size-8 cursor-pointer items-center justify-center rounded-pill text-foreground-muted transition-colors hover:bg-foreground/7 hover:text-foreground aria-expanded:bg-foreground/7 aria-expanded:text-foreground"
        >
            <InfoIcon />
        </button>
    );
    return (
        <Popover trigger={trigger} label={text.label} floating className="w-64">
            <p className="text-sm text-foreground">
                {text.included}
                {notice &&
                    ` ${text.example(formatFinanceCents(notice.fee_cents), formatFinanceCents(notice.tax_cents))}`}
            </p>
        </Popover>
    );
}
