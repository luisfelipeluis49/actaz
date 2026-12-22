import { Form } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { Button, Notice, Section } from '@/components/ui';

import { formatFinanceCents } from '../../../../i18n/finance-money';
import FormFromButton, { FormEnd } from '../FormFromButton';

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
        <Section id={id} title={title} description={intro}>
            {children}
        </Section>
    );
}

export function FormTitle({ children }: { children: ReactNode }) {
    return <h3 className="font-serif text-lg text-foreground sm:col-span-2">{children}</h3>;
}

export function WarningNote({ children }: { children: ReactNode }) {
    return (
        <Notice tone="warning" className="w-full">
            {children}
        </Notice>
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

export const formGridClass = 'grid gap-4 sm:grid-cols-2';

type NewRecordProps = { title: string; action: string; submit: string; children: ReactNode };

function NewRecordFields({ title, action, submit, children, close }: NewRecordProps & { close: () => void }) {
    return (
        <Form action={action} method="post" onSuccess={close} className={formGridClass}>
            {({ errors, processing }) => (
                <>
                    <FormTitle>{title}</FormTitle>
                    {children}
                    <FormErrors errors={errors} />
                    <div className="sm:col-span-2">
                        <FormEnd onCancel={close}>
                            <Button type="submit" size="sm" disabled={processing}>
                                {submit}
                            </Button>
                        </FormEnd>
                    </div>
                </>
            )}
        </Form>
    );
}

/** A button that becomes the form for a new fee record. A refused form stays open with what was typed. */
export function NewRecordForm(props: NewRecordProps) {
    return (
        <FormFromButton
            button={props.title}
            className="mt-5"
            form={(close) => <NewRecordFields {...props} close={close} />}
        />
    );
}
