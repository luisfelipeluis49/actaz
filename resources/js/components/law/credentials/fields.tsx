import type { ReactNode } from 'react';

import { FormField, Input, type InputProps } from '../../ui';
import { choiceClass, InlineError } from '../../deadlines/surface';

type TextFieldProps = Omit<InputProps, 'onChange' | 'value' | 'name'> & {
    name: string;
    label: string;
    value: string;
    onValue: (value: string) => void;
    hint?: ReactNode;
    error?: string;
};

/** Labelled text input bound to one form key, with hint and inline error. */
export function TextField({ name, label, value, onValue, hint, error, required, ...rest }: TextFieldProps) {
    return (
        <FormField id={`cred-${name}`} label={label} hint={hint} error={error} required={required}>
            <Input {...rest} name={name} value={value} onChange={(e) => onValue(e.target.value)} />
        </FormField>
    );
}

type CheckboxProps = {
    id: string;
    name: string;
    checked: boolean;
    onChange: (value: boolean) => void;
    label: ReactNode;
    error?: string;
};

/** Required consent/acknowledgement checkbox with its error announced as an alert. */
export function ConsentCheckbox({ id, name, checked, onChange, label, error }: CheckboxProps) {
    return (
        <div>
            <div className="flex items-start gap-2">
                <input
                    id={id}
                    name={name}
                    type="checkbox"
                    checked={checked}
                    onChange={(e) => onChange(e.target.checked)}
                    aria-invalid={error ? true : undefined}
                    aria-describedby={error ? `${id}-error` : undefined}
                    className={`${choiceClass} mt-0.5`}
                />
                <label htmlFor={id} className="text-sm text-foreground">
                    {label}
                </label>
            </div>
            <InlineError id={`${id}-error`} error={error} role="alert" />
        </div>
    );
}

/** `YYYY-MM-DD` from a date input as the server's local `YYYY-MM-DDTHH:MM` (end of day), or null. */
export function expiresPayload(value: string): string | null {
    const date = value.trim();
    return date ? `${date}T23:59` : null;
}

export function optionalText(value: string): string | null {
    const text = value.trim();
    return text ? text : null;
}
