import { type ReactNode, type RefObject, useEffect, useId, useRef } from 'react';

import { Button, cn, Dialog, type DialogSize, Notice } from '../../../ui';

/** What the dialog needs from Inertia's `useForm`. */
type FormState = { data: object; errors: Partial<Record<string, string>>; processing: boolean };

export type FormDialogProps = {
    title: string;
    description?: ReactNode;
    size?: DialogSize;
    form: FormState;
    onSubmit: () => void;
    onClose: () => void;
    /** Verb and object: "Registrar despesa". */
    submitLabel: string;
    tone?: 'primary' | 'danger';
    disabled?: boolean;
    className?: string;
    children: ReactNode;
};

/** Refusals that belong to no field on screen, such as the separation of duties. */
function looseErrors({ data, errors }: FormState): string[] {
    const loose = Object.entries(errors).filter(([name, message]) => message && !(name in data));
    return loose.map(([, message]) => message as string);
}

/** The first field the server refused gets the focus, once its message is in place. */
function useFocusOnError(ref: RefObject<HTMLFormElement | null>, { errors, processing }: FormState) {
    const refused = Object.values(errors).filter(Boolean).join('\n');
    useEffect(() => {
        if (refused && !processing) ref.current?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus();
    }, [ref, refused, processing]);
}

/**
 * A form that is built when asked for: it opens out of the button that was pressed and folds back
 * when it is saved. Draw it only while it is open, so each time starts with fresh fields.
 */
export function FormDialog(props: FormDialogProps) {
    const { form, onSubmit, onClose, submitLabel, tone = 'primary', disabled, className, children, ...dialog } = props;
    const id = useId();
    const ref = useRef<HTMLFormElement>(null);
    useFocusOnError(ref, form);
    const refusals = looseErrors(form);
    const footer = (
        <>
            <Button variant="secondary" onClick={onClose}>
                Cancelar
            </Button>
            <Button type="submit" form={id} variant={tone} loading={form.processing} disabled={disabled}>
                {submitLabel}
            </Button>
        </>
    );
    return (
        <Dialog {...dialog} open onClose={onClose} closeOnBackdrop={false} footer={footer}>
            <form
                ref={ref}
                id={id}
                onSubmit={(event) => {
                    event.preventDefault();
                    if (!form.processing) onSubmit();
                }}
                className={cn('grid gap-4 sm:grid-cols-2', className)}
            >
                {refusals.length > 0 && (
                    <Notice tone="danger" role="alert" className={WIDE}>
                        {refusals.join(' ')}
                    </Notice>
                )}
                {children}
            </form>
        </Dialog>
    );
}

/** A field that takes both columns of a form. */
export const WIDE = 'sm:col-span-2';
