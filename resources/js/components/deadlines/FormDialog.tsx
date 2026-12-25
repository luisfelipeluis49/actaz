import { type ReactNode, type RefObject, useEffect, useId, useRef, useState } from 'react';

import { Unfold } from '../motion';
import { Button, cn, Dialog, type DialogSize, Notice } from '../ui';

/** What these forms need from Inertia's `useForm`. */
export type FormState = { data: object; errors: Partial<Record<string, string>>; processing: boolean };

/** A field that takes both columns of a form. */
export const WIDE = 'sm:col-span-2';

/** The first field the server refused gets the focus, once its message is in place. */
export function useFocusOnError(ref: RefObject<HTMLElement | null>, { errors, processing }: Omit<FormState, 'data'>) {
    const refused = Object.values(errors).filter(Boolean).join('\n');
    useEffect(() => {
        if (refused && !processing) ref.current?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus();
    }, [ref, refused, processing]);
}

/** A refusal that belongs to no field on screen, such as a step someone else has already taken. */
export function Refusal({ form: { data, errors } }: { form: FormState }) {
    const loose = Object.entries(errors).filter(([name, message]) => message && !(name in data));
    if (loose.length === 0) return null;
    return (
        <Notice tone="danger" role="alert" className={WIDE}>
            {loose.map(([, message]) => message).join(' ')}
        </Notice>
    );
}

export type FormDialogProps = {
    title: string;
    description?: ReactNode;
    size?: DialogSize;
    /** While sending: the dialog cannot be dismissed. */
    busy?: boolean;
    form: FormState;
    onSubmit: () => void;
    onClose: () => void;
    /** Verb and object: "Registrar protocolo". Without one there is nothing to send yet. */
    submitLabel?: string;
    tone?: 'primary' | 'danger';
    /** The way back, when "Cancelar" would read as the action itself. */
    dismissLabel?: string;
    /** Something the person must do first; say what next to the fields. */
    submitDisabled?: boolean;
    /** Another way out of the record, at the far end of the buttons: "Excluir tarefa". */
    aside?: ReactNode;
    children: ReactNode;
};

/**
 * A form that is built when asked for: it opens out of the button that was pressed and folds back
 * when it is saved. Draw it only while it is open, so each time starts with fresh fields.
 */
export function FormDialog(props: FormDialogProps) {
    const { form, onSubmit, onClose, submitLabel, tone = 'primary', aside, children, ...rest } = props;
    const { dismissLabel = 'Cancelar', submitDisabled = false, ...dialog } = rest;
    const id = useId();
    const ref = useRef<HTMLFormElement>(null);
    useFocusOnError(ref, form);
    const footer = (
        <>
            {aside && <div className="mr-auto">{aside}</div>}
            <Button variant="secondary" onClick={onClose}>
                {dismissLabel}
            </Button>
            {submitLabel && (
                <Button type="submit" form={id} variant={tone} loading={form.processing} disabled={submitDisabled}>
                    {submitLabel}
                </Button>
            )}
        </>
    );
    return (
        <Dialog {...dialog} open onClose={onClose} closeOnBackdrop={false} footer={footer}>
            <form
                ref={ref}
                id={id}
                noValidate
                onSubmit={(event) => {
                    event.preventDefault();
                    if (!form.processing) onSubmit();
                }}
                className="grid gap-x-4 gap-y-5 sm:grid-cols-2"
            >
                <Refusal form={form} />
                {children}
            </form>
        </Dialog>
    );
}

/** A few fields that belong together, under their own small title. */
export function FieldGroup({ title, children }: { title: string; children: ReactNode }) {
    return (
        <fieldset className={cn('grid min-w-0 gap-x-4 gap-y-4 sm:grid-cols-2', WIDE)}>
            <legend className="mb-3 text-[0.8125rem] font-semibold text-foreground-muted">{title}</legend>
            {children}
        </fieldset>
    );
}

type MoreOptionsProps = {
    /** Something in here has a value or an error, so it cannot stay hidden. */
    holds: boolean;
    /** What is inside, in a few words: "tribunal e prazo em dobro". */
    about?: string;
    label?: string;
    className?: string;
    children: ReactNode;
};

/** Fields few people need. The button turns into them; it opens by itself for a value or a refusal inside. */
export function MoreOptions({ holds, about, label = 'Mais opções', className = WIDE, children }: MoreOptionsProps) {
    const [asked, setAsked] = useState(false);
    const less = (close: () => void) => (
        <Button variant="ghost" size="sm" onClick={close} className="-ml-3.5">
            Menos opções
        </Button>
    );
    return (
        <div className={className}>
            <Unfold
                label={label}
                open={asked || holds}
                onOpenChange={setAsked}
                className="rounded-card border border-border"
                trigger={(props) => (
                    <Button {...props} variant="secondary" size="sm" leadingIcon={<PlusIcon />}>
                        {label}
                        {about && <span className="font-normal text-foreground-muted max-sm:hidden">{about}</span>}
                    </Button>
                )}
            >
                {(close) => (
                    <div className="space-y-4">
                        <div className="grid gap-x-4 gap-y-4 sm:grid-cols-2">{children}</div>
                        {!holds && less(close)}
                    </div>
                )}
            </Unfold>
        </div>
    );
}

export function PlusIcon({ className = 'size-4' }: { className?: string }) {
    return (
        <svg
            aria-hidden="true"
            viewBox="0 0 24 24"
            className={className}
            fill="none"
            stroke="currentColor"
            strokeWidth="2"
            strokeLinecap="round"
        >
            <path d="M12 5.5v13M5.5 12h13" />
        </svg>
    );
}
