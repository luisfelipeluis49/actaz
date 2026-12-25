import type { ChangeEventHandler, ReactNode } from 'react';

import { FormField, Input, type InputProps, Select, type SelectOption, Textarea } from '@/components/ui';

/** The case being edited (`null` on create), as sent to `Cases/Form`. */
export interface CaseView {
    id: number;
    case_type: string;
    title: string;
    /** No key opens the text of the case, so its five fields come empty (#519). */
    has_unreadable_text: boolean;
    status: string;
    case_number: string | null;
    court: string | null;
    court_unit: string | null;
    district: string | null;
    state: string | null;
    instance: string | null;
    phase: string | null;
    practice_area: string | null;
    client_polo: string | null;
    subject: string | null;
    opposing_party: string | null;
    cause_value: string | null;
    opened_on: string | null;
    closed_on: string | null;
    description: string | null;
    contact_id: number | null;
    responsible_user_id: number | null;
    is_sealed: boolean;
    updated_at: string;
}

/** What the won opportunity that a new case comes from already tells. Nothing is saved before the person saves. */
export interface CaseSuggestion {
    contact_id: number;
    practice_area: string | null;
}

export type Errors = Record<string, string>;

interface FieldProps {
    name: string;
    label: string;
    errors: Errors;
    hint?: string;
    required?: boolean;
    className?: string;
    children: ReactNode;
}

/** A labelled control named `name` with the id `case-<name>`, as the server's error keys expect. */
export function CaseField({ name, label, errors, hint, required, className, children }: FieldProps) {
    return (
        <FormField
            id={`case-${name}`}
            label={label}
            error={errors[name]}
            hint={hint}
            required={required}
            className={className}
        >
            {children}
        </FormField>
    );
}

export const labelOptions = (labels: Record<string, string>): SelectOption[] =>
    Object.entries(labels).map(([value, label]) => ({ value, label }));

type TextProps = Omit<FieldProps, 'children'> & Omit<InputProps, 'name'> & { defaultValue: string };

/** Uncontrolled text-like input field (the Inertia <Form> reads the values on submit). */
export function TextField({ name, label, errors, hint, required, className, ...input }: TextProps) {
    return (
        <CaseField name={name} label={label} errors={errors} hint={hint} required={required} className={className}>
            <Input name={name} {...input} />
        </CaseField>
    );
}

type SelectProps = Omit<FieldProps, 'children'> & {
    options: SelectOption[];
    placeholder?: string;
    defaultValue: string | number;
    onChange?: ChangeEventHandler<HTMLSelectElement>;
};

/** Uncontrolled select field; `placeholder` is the empty "Não informada" style option. */
export function SelectField({ name, label, errors, hint, required, className, ...select }: SelectProps) {
    return (
        <CaseField name={name} label={label} errors={errors} hint={hint} required={required} className={className}>
            <Select name={name} {...select} />
        </CaseField>
    );
}

export function TextareaField({
    name,
    label,
    errors,
    className,
    defaultValue,
}: Omit<FieldProps, 'children'> & { defaultValue: string }) {
    return (
        <CaseField name={name} label={label} errors={errors} className={className}>
            <Textarea name={name} rows={5} defaultValue={defaultValue} />
        </CaseField>
    );
}

export function Fieldset({
    legend,
    children,
    tone = 'plain',
}: {
    legend: string;
    children: ReactNode;
    tone?: 'plain' | 'warning';
}) {
    const surface = tone === 'warning' ? 'bg-warning-subtle' : 'bg-surface';
    return (
        <fieldset className={`rounded-card border border-border p-6 shadow-elev-1 ${surface}`}>
            <legend className="px-1 text-sm font-semibold text-foreground">{legend}</legend>
            {children}
        </fieldset>
    );
}
