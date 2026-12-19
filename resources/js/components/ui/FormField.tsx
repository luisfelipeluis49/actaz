import { createContext, type ReactNode, useContext, useId } from 'react';

import { cn } from './cn';

type FieldContextValue = { id: string; describedBy: string | undefined; invalid: boolean; required: boolean };

const FieldContext = createContext<FieldContextValue | null>(null);

/** The ids and state of the enclosing <FormField>, for custom controls. */
export function useFormField(): FieldContextValue | null {
    return useContext(FieldContext);
}

export type FormFieldProps = {
    label: ReactNode;
    /** Help text, linked with `aria-describedby`. */
    hint?: ReactNode;
    /** Error text (pt-BR); sets `aria-invalid` on the control and is linked first in `aria-describedby`. */
    error?: ReactNode;
    required?: boolean;
    /** Use an existing id for the control instead of a generated one. */
    id?: string;
    className?: string;
    children: ReactNode;
};

/**
 * Label + control + hint + error. The control inside (Input, Textarea, Select, or any control
 * using `useFormField`) gets the id, `aria-invalid` and `aria-describedby` automatically.
 */
export function FormField({ label, hint, error, required = false, id, className, children }: FormFieldProps) {
    const generated = useId();
    const controlId = id ?? `field-${generated}`;
    const hintId = hint ? `${controlId}-hint` : undefined;
    const errorId = error ? `${controlId}-error` : undefined;
    const describedBy = [errorId, hintId].filter(Boolean).join(' ') || undefined;
    const value = { id: controlId, describedBy, invalid: Boolean(error), required };
    return (
        <FieldContext.Provider value={value}>
            <div className={cn('flex flex-col gap-1.5', className)}>
                <label htmlFor={controlId} className="text-sm font-medium text-foreground">
                    {label}
                    {required && (
                        <span aria-hidden="true" className="ml-0.5 text-danger">
                            *
                        </span>
                    )}
                </label>
                {children}
                {hint && (
                    <p id={hintId} className="text-sm text-foreground-muted">
                        {hint}
                    </p>
                )}
                {error && (
                    <p id={errorId} role="alert" className="text-sm font-medium text-danger">
                        {error}
                    </p>
                )}
            </div>
        </FieldContext.Provider>
    );
}
