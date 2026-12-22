import { useId, useRef } from 'react';

import { Reveal, Thumb, type ThumbTrail } from '../motion';
import { cn } from '../ui';
import { CrmIcon, type CrmIconName } from './icons';

type Choice<T extends string> = { value: T; label: string; icon?: CrmIconName };

type FieldProps<T extends string> = {
    id?: string;
    label: string;
    name: string;
    value: T | '';
    choices: Choice<T>[];
    onChange: (value: T) => void;
    error?: string;
    /** `false`: it may stay unanswered. */
    required?: boolean;
    /** Takes the answer back: another click on the chosen one. */
    onClear?: () => void;
};

const CHIP =
    'relative inline-flex h-8 cursor-pointer items-center gap-2 rounded-pill px-3 text-sm font-medium whitespace-nowrap transition-colors has-[:focus-visible]:outline-2 has-[:focus-visible]:outline-ring';

type ChipProps<T extends string> = Pick<FieldProps<T>, 'name' | 'onChange' | 'required' | 'onClear'> & {
    choice: Choice<T>;
    chosen: boolean;
    invalid: boolean;
    trail: ThumbTrail;
};

function Chip<T extends string>({ choice, chosen, invalid, trail, onChange, onClear, ...field }: ChipProps<T>) {
    return (
        <label className={cn(CHIP, chosen ? 'text-foreground' : 'text-foreground-muted hover:text-foreground')}>
            {chosen && <Thumb trail={trail} className="ax-pill-clear absolute inset-0 rounded-pill" />}
            <input
                {...field}
                type="radio"
                value={choice.value}
                checked={chosen}
                aria-invalid={invalid || undefined}
                onChange={() => onChange(choice.value)}
                onClick={chosen ? onClear : undefined}
                className="absolute inset-0 cursor-pointer appearance-none opacity-0"
            />
            {choice.icon && <CrmIcon name={choice.icon} className="relative size-4" />}
            <span className="relative">{choice.label}</span>
        </label>
    );
}

/** One choice among a few, all in sight: radio buttons drawn as chips, with a mark that glides. */
export function ChoiceField<T extends string>(props: FieldProps<T>) {
    const { id, label, name, value, choices, onChange, error, required = true, onClear } = props;
    const trail: ThumbTrail = useRef(null);
    const errorId = useId();
    return (
        <fieldset id={id} className="min-w-0" aria-describedby={error ? errorId : undefined}>
            <legend className="mb-1.5 text-sm font-medium text-foreground">
                {label}
                {required && (
                    <span aria-hidden="true" className="ml-0.5 text-danger">
                        *
                    </span>
                )}
            </legend>
            <div className="inline-flex max-w-full flex-wrap gap-0.5 rounded-[1.25rem] bg-foreground/7 p-1">
                {choices.map((choice) => (
                    <Chip
                        key={choice.value}
                        {...{ choice, name, required, trail, onChange, onClear }}
                        chosen={choice.value === value}
                        invalid={Boolean(error)}
                    />
                ))}
            </div>
            {error && (
                <Reveal>
                    <p id={errorId} role="alert" className="pt-1.5 text-sm font-medium text-danger">
                        {error}
                    </p>
                </Reveal>
            )}
        </fieldset>
    );
}
