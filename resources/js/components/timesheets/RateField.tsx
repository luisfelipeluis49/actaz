import { type ReactNode, useState } from 'react';

import { AgreedFeeInfo } from '../finance/AgreedFeeInfo';
import { parseBrlCents } from '../finance/part-b/money';
import { FormField, Input } from '../ui';

/** Some text that is not an amount in reais. An empty field is fine: it means that there is no rate. */
const wrongRate = (typed: string) => typed.trim() !== '' && parseBrlCents(typed) === null;

type Props = {
    label: string;
    value: string;
    onChange: (typed: string) => void;
    hint?: ReactNode;
    error?: ReactNode;
    /** Of the input itself. */
    className?: string;
};

/**
 * An hourly rate as people write it, `1.500,00`. The server reads the same text, keeps cents and refuses a wrong one
 * with the same sentence, so the form can always be sent.
 */
export function RateField({ label, value, onChange, hint, error, className }: Props) {
    const [left, setLeft] = useState(false);
    const wrong = left && wrongRate(value);
    return (
        <FormField
            label={label}
            aside={<AgreedFeeInfo />}
            hint={hint}
            error={wrong ? 'Escreva um valor em reais, como 1.500,00.' : error}
        >
            <Input
                className={className}
                inputMode="decimal"
                placeholder="0,00"
                value={value}
                onChange={(event) => onChange(event.target.value)}
                onBlur={() => setLeft(true)}
            />
        </FormField>
    );
}
