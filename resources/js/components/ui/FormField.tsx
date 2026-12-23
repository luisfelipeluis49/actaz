import { createContext, type ReactNode, useContext, useId, useRef } from 'react';

import { useRoom } from '../motion/Reveal';
import { Swap } from '../motion/Swap';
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
    /** A control beside the label and outside it, like a button that explains the field. */
    aside?: ReactNode;
    children: ReactNode;
};

/** The error opens its own room under the control, so the fields below slide instead of jumping. */
function FieldError({ id, children }: { id: string; children: ReactNode }) {
    const ref = useRef<HTMLParagraphElement>(null);
    useRoom(ref);
    return (
        <p ref={ref} id={id} role="alert" className="text-sm font-medium text-danger">
            {typeof children === 'string' ? <Swap value={children}>{children}</Swap> : children}
        </p>
    );
}

/**
 * Label + control + hint + error. The control inside (Input, Textarea, Select, or any control
 * using `useFormField`) gets the id, `aria-invalid` and `aria-describedby` automatically.
 */
export function FormField({ label, hint, error, required = false, id, className, aside, children }: FormFieldProps) {
    const generated = useId();
    const controlId = id ?? `field-${generated}`;
    const hintId = hint ? `${controlId}-hint` : undefined;
    const errorId = error ? `${controlId}-error` : undefined;
    const describedBy = [errorId, hintId].filter(Boolean).join(' ') || undefined;
    const value = { id: controlId, describedBy, invalid: Boolean(error), required };
    const name = (
        <label htmlFor={controlId} className="text-sm font-medium text-foreground">
            {label}
            {required && (
                <span aria-hidden="true" className="ml-0.5 text-danger">
                    *
                </span>
            )}
        </label>
    );
    return (
        <FieldContext.Provider value={value}>
            <div className={cn('flex flex-col gap-1.5', className)}>
                {aside ? (
                    <div className="flex items-center gap-1">
                        {name}
                        {aside}
                    </div>
                ) : (
                    name
                )}
                {children}
                {hint && (
                    <p id={hintId} className="text-sm text-foreground-muted">
                        {hint}
                    </p>
                )}
                {error && errorId && <FieldError id={errorId}>{error}</FieldError>}
            </div>
        </FieldContext.Provider>
    );
}
