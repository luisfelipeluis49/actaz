import type { ReactNode } from 'react';

import { FormField, Input } from '../../ui';

type Props = {
    /** Id prefix: `${prefix}-from` / `${prefix}-until` (kept from the original markup). */
    prefix: string;
    from: string;
    until: string;
    fromLabel: ReactNode;
    untilLabel: ReactNode;
    type?: 'month' | 'date';
};

/** The `from`/`until` pair used by the finance period filters (field names are part of the GET contract). */
export function MonthRangeFields({ prefix, from, until, fromLabel, untilLabel, type = 'month' }: Props) {
    return (
        <>
            <FormField id={`${prefix}-from`} label={fromLabel}>
                <Input name="from" type={type} required defaultValue={from} />
            </FormField>
            <FormField id={`${prefix}-until`} label={untilLabel}>
                <Input name="until" type={type} required defaultValue={until} />
            </FormField>
        </>
    );
}
