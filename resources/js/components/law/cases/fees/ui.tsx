import type { ReactNode } from 'react';

import { Card } from '@/components/ui';

import { formatFinanceCents } from '../../../../i18n/finance-money';

/** Large touch targets for the fee forms (≥ 48px). */
export const bigControl = 'h-12! text-base!';

export function Money({ cents }: { cents: string }) {
    return <span className="tabular-nums">{formatFinanceCents(cents)}</span>;
}

/** A label wrapping its control (implicit association), as the fee forms always did. */
export function FeeLabel({ text, wide, children }: { text: string; wide?: boolean; children: ReactNode }) {
    return (
        <label className={`grid gap-1 text-sm font-medium text-foreground ${wide ? 'sm:col-span-2' : ''}`}>
            {text}
            {children}
        </label>
    );
}

/** Every server error of an Inertia <Form>, each as an alert. */
export function FormErrors({ errors, wide = true }: { errors: Record<string, string>; wide?: boolean }) {
    return (
        <>
            {Object.entries(errors).map(([key, value]) => (
                <p key={key} role="alert" className={`text-sm text-danger ${wide ? 'sm:col-span-2' : ''}`}>
                    {value}
                </p>
            ))}
        </>
    );
}

export function FeeSection({
    id,
    title,
    intro,
    children,
}: {
    id: string;
    title: string;
    intro?: string;
    children: ReactNode;
}) {
    return (
        <Card as="section" aria-labelledby={id} className="p-5">
            <h2 id={id} className={`font-serif text-xl text-foreground ${intro ? 'mb-2' : 'mb-4'}`}>
                {title}
            </h2>
            {intro && <p className="mb-4 text-sm text-foreground-muted">{intro}</p>}
            {children}
        </Card>
    );
}

export function FormTitle({ children }: { children: ReactNode }) {
    return <h3 className="font-serif text-lg text-foreground sm:col-span-2">{children}</h3>;
}

export function WarningNote({ children }: { children: ReactNode }) {
    return (
        <div className="w-full rounded-control border border-border bg-warning-subtle p-3 text-sm text-warning-emphasis">
            {children}
        </div>
    );
}

export function ConfirmCheckbox({ name, children }: { name: string; children: ReactNode }) {
    return (
        <label className="flex min-h-12 items-center gap-2 text-sm text-foreground">
            <input type="checkbox" name={name} value="true" className="ax-focus-ring size-5 accent-primary" />
            {children}
        </label>
    );
}

export const formGridClass = 'grid gap-4 border-t border-border pt-5 sm:grid-cols-2';
