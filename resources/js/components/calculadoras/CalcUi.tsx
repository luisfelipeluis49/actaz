import type { FormEvent, ReactNode } from 'react';

import { Button, Card, FormField, Input, type InputProps } from '../ui';

/** Solid calculator card: calculators never sit on glass. */
export function CalcSection({ title, children, id }: { title: string; children: ReactNode; id: string }) {
    return (
        <Card as="section" aria-labelledby={`${id}-title`} className="p-4">
            <h2 id={`${id}-title`} className="mb-3 text-base font-semibold text-foreground">
                {title}
            </h2>
            {children}
        </Card>
    );
}

export function CalcForm(props: {
    onSubmit: (event: FormEvent) => void;
    processing: boolean;
    submitLabel: string;
    children: ReactNode;
}) {
    return (
        <form onSubmit={props.onSubmit} className="grid gap-3 md:grid-cols-2">
            {props.children}
            <div className="md:col-span-2">
                <Button type="submit" disabled={props.processing}>
                    {props.submitLabel}
                </Button>
            </div>
        </form>
    );
}

/** Labelled text input for a calculator form field. */
export function CalcInput({ id, label, hint, ...input }: InputProps & { id: string; label: string; hint?: string }) {
    return (
        <FormField id={id} label={label} hint={hint}>
            <Input {...input} />
        </FormField>
    );
}

/** Two-column label/value summary with right-aligned tabular figures. */
export function CalcSummary({ rows }: { rows: { label: string; value: ReactNode; strong?: boolean }[] }) {
    return (
        <dl className="mt-4 grid gap-1 text-sm sm:grid-cols-2">
            {rows.map((row) => (
                <div key={row.label} className="contents">
                    <dt className={row.strong ? 'font-semibold text-foreground' : 'text-foreground-muted'}>
                        {row.label}
                    </dt>
                    <dd className={`text-right text-foreground tabular-nums ${row.strong ? 'font-semibold' : ''}`}>
                        {row.value}
                    </dd>
                </div>
            ))}
        </dl>
    );
}

export function NoteList({ lines }: { lines: readonly string[] }) {
    return (
        <ul className="list-disc pl-5 text-xs text-foreground-muted">
            {lines.map((line) => (
                <li key={line}>{line}</li>
            ))}
        </ul>
    );
}
