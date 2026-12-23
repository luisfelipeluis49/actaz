import { type FocusEvent, type ReactNode, useState } from 'react';

import { termsText as text } from '../../../i18n/proposals';
import { cn, FormField, Input } from '../../ui';
import { formatAmount, parseAmount, type Unit } from './amounts';

type AmountFieldProps = {
    id?: string;
    label: string;
    /** In cents, or in hundredths of a percent. */
    value: number | null;
    onChange: (value: number | null) => void;
    unit?: Unit;
    hint?: string;
    error?: string;
    required?: boolean;
    aside?: ReactNode;
};

/** What the person is typing stays as typed; it takes its final form when they leave the field. */
function useTyping({ value, onChange, unit = 'R$' }: Pick<AmountFieldProps, 'value' | 'onChange' | 'unit'>) {
    const [typed, setTyped] = useState<string | null>(null);
    const [wrong, setWrong] = useState(false);
    const isBad = (content: string) => content.trim() !== '' && parseAmount(content, unit) === null;

    function type(input: HTMLInputElement) {
        const bad = isBad(input.value);
        input.setCustomValidity(bad ? (unit === '%' ? text.badPercentage : text.badAmount) : '');
        setTyped(input.value);
        setWrong((last) => last && bad);
        onChange(parseAmount(input.value, unit));
    }

    function leave({ currentTarget }: FocusEvent<HTMLInputElement>) {
        const bad = isBad(currentTarget.value);
        setWrong(bad);
        if (!bad) setTyped(null);
    }

    return { shown: typed ?? formatAmount(value, unit), wrong, type, leave };
}

/** Money or a percentage, with its unit inside the field. */
export function AmountField({ label, unit = 'R$', hint, error, required, id, aside, ...field }: AmountFieldProps) {
    const { shown, wrong, type, leave } = useTyping({ ...field, unit });
    const isMoney = unit === 'R$';
    const problem = wrong ? (isMoney ? text.badAmount : text.badPercentage) : error;
    const name = (
        <>
            {label}
            <span className="sr-only">{isMoney ? text.inReais : text.inPercent}</span>
        </>
    );
    return (
        <FormField id={id} label={name} hint={hint} error={problem} required={required} aside={aside}>
            <div className="relative">
                <Input
                    inputMode="decimal"
                    autoComplete="off"
                    maxLength={18}
                    value={shown}
                    onChange={(event) => type(event.currentTarget)}
                    onBlur={leave}
                    className={cn('tabular-nums', isMoney ? 'pl-10' : 'pr-9')}
                />
                <span
                    aria-hidden="true"
                    className={cn(
                        'pointer-events-none absolute inset-y-0 flex items-center text-sm text-foreground-muted',
                        isMoney ? 'left-3' : 'right-3.5',
                    )}
                >
                    {unit}
                </span>
            </div>
        </FormField>
    );
}

type CountFieldProps = {
    id?: string;
    label: string;
    value: number | null;
    onChange: (value: number | null) => void;
    max: number;
    unit?: string;
    required?: boolean;
};

/** A whole number: hours, months, days. */
export function CountField({ id, label, value, onChange, max, unit, required }: CountFieldProps) {
    return (
        <FormField id={id} label={label} required={required}>
            <div className="relative">
                <Input
                    type="number"
                    min="1"
                    max={max}
                    step="1"
                    value={value ?? ''}
                    onChange={({ target }) => onChange(target.value === '' ? null : Number(target.value))}
                    className={cn('tabular-nums', unit && 'pr-28')}
                />
                {unit && (
                    <span className="pointer-events-none absolute inset-y-0 right-3.5 flex items-center text-sm text-foreground-muted">
                        {unit}
                    </span>
                )}
            </div>
        </FormField>
    );
}
