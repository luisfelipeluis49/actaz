import type { AriaAttributes, InputHTMLAttributes, Ref, TextareaHTMLAttributes } from 'react';

import { cn } from './cn';
import { useFormField } from './FormField';

export { FormField, type FormFieldProps, useFormField } from './FormField';

export const controlBase =
    'ax-focus-ring w-full rounded-control border border-border-strong bg-input px-3 text-sm text-foreground transition-colors duration-150 ease-standard placeholder:text-foreground-muted hover:border-foreground-muted focus-visible:bg-surface-elevated disabled:cursor-not-allowed disabled:opacity-60 aria-invalid:border-danger';

type FieldAria = {
    id?: string;
    'aria-invalid'?: AriaAttributes['aria-invalid'];
    'aria-describedby'?: string;
    required?: boolean;
};

/** Merges the enclosing FormField's id and ARIA state into a control's own props. */
export function useFieldAria<T extends FieldAria>(props: T): T {
    const field = useFormField();
    if (!field) return props;
    const describedBy = [field.describedBy, props['aria-describedby']].filter(Boolean).join(' ') || undefined;
    return {
        ...props,
        id: props.id ?? field.id,
        required: props.required ?? (field.required || undefined),
        'aria-invalid': props['aria-invalid'] ?? (field.invalid || undefined),
        'aria-describedby': describedBy,
    };
}

export type InputProps = InputHTMLAttributes<HTMLInputElement> & { ref?: Ref<HTMLInputElement> };

/** Text input. Inside <FormField> it is labelled and linked to its hint and error. */
export function Input({ className, type = 'text', ...props }: InputProps) {
    const aria = useFieldAria(props);
    return <input {...aria} type={type} className={cn(controlBase, 'h-10', className)} />;
}

export type TextareaProps = TextareaHTMLAttributes<HTMLTextAreaElement> & { ref?: Ref<HTMLTextAreaElement> };

export function Textarea({ className, rows = 4, ...props }: TextareaProps) {
    const aria = useFieldAria(props);
    return <textarea {...aria} rows={rows} className={cn(controlBase, 'min-h-20 py-2 leading-relaxed', className)} />;
}
