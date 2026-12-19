import type { Ref, SelectHTMLAttributes } from 'react';

import { cn } from './cn';
import { controlBase, useFieldAria } from './Input';

export type SelectOption = { value: string; label: string; disabled?: boolean };

export type SelectProps = SelectHTMLAttributes<HTMLSelectElement> & {
    /** Options to render; or pass <option>/<optgroup> children. */
    options?: SelectOption[];
    /** First, empty option (e.g. "Selecione…"). */
    placeholder?: string;
    ref?: Ref<HTMLSelectElement>;
};

/**
 * Native <select> with the design-system styling: keeps the platform picker, keyboard and
 * screen-reader behaviour. Inside <FormField> it gets the label, `aria-invalid` and
 * `aria-describedby`.
 */
export function Select({ options, placeholder, className, children, ...props }: SelectProps) {
    const aria = useFieldAria(props);
    return (
        <div className="relative">
            <select {...aria} className={cn(controlBase, 'h-10 appearance-none pr-9', className)}>
                {placeholder !== undefined && <option value="">{placeholder}</option>}
                {options?.map((option) => (
                    <option key={option.value} value={option.value} disabled={option.disabled}>
                        {option.label}
                    </option>
                ))}
                {children}
            </select>
            <svg
                aria-hidden="true"
                viewBox="0 0 24 24"
                className="pointer-events-none absolute top-1/2 right-3 size-4 -translate-y-1/2 text-foreground-muted"
                fill="none"
                stroke="currentColor"
                strokeWidth="2"
            >
                <path d="m6 9 6 6 6-6" strokeLinecap="round" strokeLinejoin="round" />
            </svg>
        </div>
    );
}
